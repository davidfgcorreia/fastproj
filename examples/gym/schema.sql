-- The part of the gym app where a mistake costs the most: places, money, and keeping gyms apart.
create table gym (id int primary key, name text not null);
create table class (
  id int primary key, gym_id int not null references gym, starts_at timestamptz not null,
  places int not null check (places > 0), taken int not null default 0,
  constraint never_overbooked check (taken between 0 and places)
);
create table booking (
  id bigint generated always as identity primary key,
  gym_id int not null references gym, class_id int not null references class, member_id int not null,
  state text not null check (state in ('booked', 'waiting', 'cancelled')),
  unique (class_id, member_id)
);
create index on booking (class_id, id) where state = 'waiting';
create table payment_event (id text primary key, gym_id int not null, member_id int not null, credits int not null);
create table credit (gym_id int not null, member_id int not null, amount int not null default 0, primary key (gym_id, member_id));
create table reminder (id bigint generated always as identity primary key, booking_id bigint not null, sent_at timestamptz);

-- Locks the class first, so all bookings and cancellations of one class happen one after the other.
create function book(the_class int, the_member int) returns text language plpgsql as $$
declare c class; answer text; known text;
begin
  select * into strict c from class where id = the_class for update;
  select state into known from booking where class_id = the_class and member_id = the_member;
  if known in ('booked', 'waiting') then return known; end if;
  answer := case when c.taken < c.places then 'booked' else 'waiting' end;
  -- Who comes back after cancelling goes to the end of the list.
  delete from booking where class_id = the_class and member_id = the_member;
  insert into booking (gym_id, class_id, member_id, state) values (c.gym_id, the_class, the_member, answer);
  if answer = 'booked' then update class set taken = taken + 1 where id = the_class; end if;
  return answer;
end $$;

create function cancel(the_class int, the_member int) returns void language plpgsql as $$
declare was text; next_one bigint;
begin
  perform 1 from class where id = the_class for update;
  select state into was from booking where class_id = the_class and member_id = the_member;
  if was is null or was = 'cancelled' then return; end if;
  update booking set state = 'cancelled' where class_id = the_class and member_id = the_member;
  if was = 'waiting' then return; end if;
  select id into next_one from booking where class_id = the_class and state = 'waiting' order by id limit 1;
  if next_one is null then update class set taken = taken - 1 where id = the_class;
  else update booking set state = 'booked' where id = next_one; end if;
end $$;

-- What a developer writes first: count, then insert. It is here to show that the test can fail.
create function book_naive(the_class int, the_member int) returns text language plpgsql as $$
declare full_up boolean;
begin
  select count(*) >= (select places from class where id = the_class) into full_up
    from booking where class_id = the_class and state = 'booked';
  insert into booking (gym_id, class_id, member_id, state)
    select gym_id, id, the_member, case when full_up then 'waiting' else 'booked' end from class where id = the_class;
  return 'done';
end $$;

-- A payment is counted once, however often the payment service reports it.
create function paid(event text, the_gym int, the_member int, credits int) returns boolean language plpgsql as $$
begin
  insert into payment_event values (event, the_gym, the_member, credits) on conflict do nothing;
  if not found then return false; end if;
  insert into credit values (the_gym, the_member, credits)
    on conflict (gym_id, member_id) do update set amount = credit.amount + excluded.amount;
  return true;
end $$;

-- The app signs in as `app`, which only sees the gym that the request is for.
create role app login password 'app';
grant select, insert, update, delete on all tables in schema public to app;
revoke all on reminder from app; -- Only the worker needs it.
do $$ declare t text; begin
  foreach t in array array['class', 'booking', 'payment_event', 'credit'] loop
    execute format('alter table %I enable row level security', t);
    execute format('create policy own_gym on %I using (gym_id = nullif(current_setting(''app.gym'', true), '''')::int)', t);
  end loop;
end $$;

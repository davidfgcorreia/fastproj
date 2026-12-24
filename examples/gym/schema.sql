-- The part of the gym app where a mistake costs the most: places, money, and keeping gyms apart.
create table gym (id int primary key, name text not null);
create table member (gym_id int not null references gym, id int not null, name text not null, primary key (gym_id, id));
create table class (
  id int primary key, gym_id int not null references gym, name text not null default 'Class', coach text not null default '', starts_at timestamptz not null, minutes int not null default 60,
  places int not null check (places > 0), taken int not null default 0,
  constraint never_overbooked check (taken between 0 and places)
);
create table booking (
  id bigint generated always as identity primary key,
  gym_id int not null references gym, class_id int not null references class, member_id int not null,
  -- `offered` holds a free place for somebody who waited, until they confirm or `offered_until` has passed.
  state text not null check (state in ('booked', 'waiting', 'offered', 'cancelled', 'missed', 'came')),
  offered_until timestamptz,
  check ((state = 'offered') = (offered_until is not null)),
  unique (class_id, member_id)
);
create index on booking (class_id, id) where state = 'waiting';
create table payment_event (id text primary key, gym_id int not null, member_id int not null, credits int not null);
create table credit (gym_id int not null, member_id int not null, amount int not null default 0 check (amount >= 0), primary key (gym_id, member_id));
create table reminder (id bigint generated always as identity primary key, booking_id bigint not null, sent_at timestamptz);

-- Everything that changes a class locks it first, so it all happens one after the other. A member's classes are locked second.
create function lock_class(the_class int) returns class language plpgsql as $$
declare c class;
begin
  select * into strict c from class where id = the_class for update;
  return c;
end $$;

-- Takes back offers that nobody confirmed in time, and offers free places to who has waited longest. Needs the lock.
create function settle(the_class int) returns void language plpgsql as $$
declare c class; next_one bigint;
begin
  with late as (update booking set state = 'missed', offered_until = null
    where class_id = the_class and state = 'offered' and offered_until <= clock_timestamp() returning 1)
  update class set taken = taken - (select count(*) from late) where id = the_class returning * into c;
  while c.taken < c.places and c.starts_at > clock_timestamp() loop
    select id into next_one from booking where class_id = the_class and state = 'waiting' order by id limit 1;
    exit when next_one is null;
    update booking set state = 'offered', offered_until = least(clock_timestamp() + interval '30 minutes', c.starts_at) where id = next_one;
    update class set taken = taken + 1 where id = the_class returning * into c;
  end loop;
end $$;

-- How many classes a member has bought and not planned yet.
create function free_classes(the_gym int, the_member int) returns int language plpgsql as $$
declare bought int;
begin
  select amount into bought from credit where gym_id = the_gym and member_id = the_member for update;
  return coalesce(bought, 0) - (select count(*) from booking where gym_id = the_gym and member_id = the_member and state = 'booked');
end $$;

create function book(the_class int, the_member int) returns text language plpgsql as $$
declare c class; answer text; known text;
begin
  perform lock_class(the_class);
  perform settle(the_class);
  select * into c from class where id = the_class;
  select state into known from booking where class_id = the_class and member_id = the_member;
  if known in ('booked', 'waiting', 'offered', 'came') then return known; end if;
  if c.starts_at <= clock_timestamp() then return 'started'; end if;
  if free_classes(c.gym_id, the_member) < 1 then return 'no classes left'; end if;
  answer := case when c.taken < c.places then 'booked' else 'waiting' end;
  -- Who comes back after cancelling goes to the end of the list.
  delete from booking where class_id = the_class and member_id = the_member;
  insert into booking (gym_id, class_id, member_id, state) values (c.gym_id, the_class, the_member, answer);
  if answer = 'booked' then update class set taken = taken + 1 where id = the_class; end if;
  return answer;
end $$;

-- The place was held for them already. Now it is theirs.
create function confirm(the_class int, the_member int) returns text language plpgsql as $$
declare c class; known text;
begin
  c := lock_class(the_class);
  perform settle(the_class);
  select state into known from booking where class_id = the_class and member_id = the_member;
  if known is distinct from 'offered' then return coalesce(known, 'not offered'); end if;
  if free_classes(c.gym_id, the_member) < 1 then return 'no classes left'; end if;
  update booking set state = 'booked', offered_until = null where class_id = the_class and member_id = the_member;
  return 'booked';
end $$;

-- Any time before the class. Also says no to an offer, and leaves the waiting list.
create function cancel(the_class int, the_member int) returns text language plpgsql as $$
declare c class; was text;
begin
  c := lock_class(the_class);
  if c.starts_at <= clock_timestamp() then return 'started'; end if;
  select state into was from booking where class_id = the_class and member_id = the_member;
  if was is null or was not in ('booked', 'waiting', 'offered') then return coalesce(was, 'nothing to cancel'); end if;
  update booking set state = 'cancelled', offered_until = null where class_id = the_class and member_id = the_member;
  if was <> 'waiting' then update class set taken = taken - 1 where id = the_class; end if;
  perform settle(the_class);
  return 'cancelled';
end $$;

-- One of the bought classes is used when the member comes, and given back when that was a mistake.
create function mark(the_class int, the_member int, is_there boolean) returns text language plpgsql as $$
declare c class; was text;
begin
  c := lock_class(the_class);
  if c.starts_at > clock_timestamp() + interval '1 hour' then return 'too early'; end if;
  select state into was from booking where class_id = the_class and member_id = the_member;
  if was is distinct from (case when is_there then 'booked' else 'came' end) then return coalesce(was, 'not booked'); end if;
  update credit set amount = amount + (case when is_there then -1 else 1 end) where gym_id = c.gym_id and member_id = the_member;
  update booking set state = case when is_there then 'came' else 'booked' end where class_id = the_class and member_id = the_member;
  return case when is_there then 'came' else 'booked' end;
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
  foreach t in array array['member', 'class', 'booking', 'payment_event', 'credit'] loop
    execute format('alter table %I enable row level security', t);
    execute format('create policy own_gym on %I using (gym_id = nullif(current_setting(''app.gym'', true), '''')::int)', t);
  end loop;
end $$;

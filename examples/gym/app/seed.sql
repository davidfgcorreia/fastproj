-- Invented people and classes, around the moment the app is started.
truncate booking, class, member, credit, payment_event, gym cascade;
insert into gym values (1, 'Northside Gym');
insert into member select 1, n, (array['Ana','Tom','Lena','Marco','Joana','Kofi','Mei','Nils','Priya','Sam','Ruth','Diego','Ines','Omar','Clara','Yuki','Pedro','Hanna','Leo','Zoe'])[n] from generate_series(1, 20) n;
insert into member select 1, 1000 + n, 'Guest ' || n from generate_series(1, 200) n;
insert into credit select 1, id, case id when 1 then 4 when 2 then 2 else 10 end from member;
insert into class (id, gym_id, name, coach, starts_at, minutes, places) values
  (1, 1, 'Morning mobility', 'Rita', now() + interval '25 minutes', 45, 12),
  (2, 1, 'Spin', 'Jonas', now() + interval '3 hours', 45, 8),
  (3, 1, 'Boxing basics', 'Amara', now() + interval '6 hours', 60, 14),
  (4, 1, 'Yoga', 'Rita', date_trunc('day', now()) + interval '1 day 9 hours', 60, 16),
  (5, 1, 'Strength', 'Jonas', date_trunc('day', now()) + interval '1 day 18 hours', 60, 20),
  (6, 1, 'Pilates', 'Amara', date_trunc('day', now()) + interval '2 days 8 hours', 50, 10);
select book(1, n) from unnest(array[1,3,4,5,6,7,8]) n;
select book(2, n) from unnest(array[3,4,5,6,7,8,9,10,11,12]) n;
select book(3, n) from unnest(array[9,10,11,12,13]) n;
select book(4, n) from unnest(array[2,14,15,16,17,18,19]) n;
select book(6, n) from unnest(array[13,14,15]) n;

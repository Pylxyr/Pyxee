with f as (
  select a.dur, a.jank_type, a.present_type, e.dur as budget
  from actual_frame_timeline_slice a
  join process p using (upid)
  left join expected_frame_timeline_slice e on e.upid = a.upid and e.name = a.name
  where p.name like 'dev.pyxee.%'
)
select count(*) as frames,
  sum(jank_type != 'None' and jank_type not like '%Buffer Stuffing%') as janky,
  round(100.0 * sum(jank_type != 'None' and jank_type not like '%Buffer Stuffing%') / count(*), 1) as janky_pct,
  sum(jank_type like '%App Deadline Missed%') as app_missed,
  round(avg(dur) / 1e6, 2) as avg_ms,
  (select round(dur / 1e6, 2) from f order by dur limit 1 offset (select count(*) * 50 / 100 from f)) as p50_ms,
  (select round(dur / 1e6, 2) from f order by dur limit 1 offset (select count(*) * 90 / 100 from f)) as p90_ms,
  (select round(dur / 1e6, 2) from f order by dur limit 1 offset (select count(*) * 99 / 100 from f)) as p99_ms,
  round(max(dur) / 1e6, 2) as max_ms
from f;

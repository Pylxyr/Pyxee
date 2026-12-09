-- Toolkit-neutral frame pacing: buffers the app's layer handed SurfaceFlinger, and the app's CPU time meanwhile.
with b as (
  select ts from slice where name like 'setBuffer %dev.pyxee.%hasBuffer=true' order by ts
), g as (
  select ts, ts - lag(ts) over (order by ts) as gap from b
), vs as (
  -- The display's frame period: the median gap.
  select gap as period from g where gap is not null order by gap limit 1 offset (select count(*) / 2 from g where gap is not null)
), active as (
  -- Gaps inside motion: longer than 100 ms means the screen was still, not a dropped frame.
  select gap from g where gap is not null and gap < 100e6
), win as (select min(ts) as s, max(ts) as e from b),
app as (select upid from process where name like 'dev.pyxee.%' and name not like '%:%' order by upid desc limit 1),
cpu as (
  select sum(min(sc.ts + sc.dur, (select e from win)) - max(sc.ts, (select s from win))) as ns
  from sched sc join thread using (utid)
  where thread.upid = (select upid from app) and sc.ts < (select e from win) and sc.ts + sc.dur > (select s from win)
)
select (select count(*) from b) as buffers,
  round((select period from vs) / 1e6, 2) as vsync_ms,
  (select sum(gap > 1.5 * (select period from vs)) from active) as late_gaps,
  (select round(sum(max(0, round(gap * 1.0 / (select period from vs)) - 1))) from active) as missed_vsyncs,
  (select round(max(gap) / 1e6, 1) from active) as worst_gap_ms,
  round((select ns from cpu) / 1e6 / (select count(*) from b), 2) as cpu_ms_per_frame

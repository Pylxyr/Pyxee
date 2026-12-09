with app as (select upid from process where name = 'dev.pyxee.app.debug'),
b as (select ts from slice where name like 'setBuffer %dev.pyxee.%hasBuffer=true' order by ts),
g as (select ts - (ts - lag(ts) over (order by ts)) as s, ts as e, ts - lag(ts) over (order by ts) as gap from b),
late as (select * from g where gap < 100e6 and gap > 1.5 * 8.33e6),
fr as (select s.ts, s.dur from slice s join thread_track tt on s.track_id = tt.id join thread using (utid)
       where thread.upid = (select upid from app) and s.name like 'Choreographer#doFrame%'),
inp as (select s.ts from slice s join thread_track tt on s.track_id = tt.id join thread using (utid)
       where thread.upid = (select upid from app) and (s.name like 'deliverInputEvent%' or s.name like '%MotionEvent%'))
select round(gap/1e6,1) gap_ms,
  (select count(*) from fr where fr.ts > late.s and fr.ts < late.e) frames_started_in_gap,
  (select round(max(fr.dur)/1e6,1) from fr where fr.ts > late.s - 9e6 and fr.ts < late.e) longest_frame_ms,
  (select count(*) from inp where inp.ts > late.s - 30e6 and inp.ts < late.e) input_near
from late

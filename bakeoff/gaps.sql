-- Where each late buffer gap falls inside its burst of motion: frames since the burst began, frames until it ends.
with b as (select ts from slice where name like 'setBuffer %dev.pyxee.%hasBuffer=true' order by ts),
g as (select ts, ts - lag(ts) over (order by ts) as gap from b),
m as (select ts, gap, sum(case when gap is null or gap >= 100e6 then 1 else 0 end) over (order by ts) as burst from g),
r as (select ts, gap, burst,
        row_number() over (partition by burst order by ts) - 1 as idx,
        count(*) over (partition by burst) as len from m)
select burst, idx as frame_in_burst, len - idx - 1 as frames_left, round(gap / 1e6, 1) as gap_ms
from r where gap < 100e6 and gap > 1.5 * 8.33e6 order by ts

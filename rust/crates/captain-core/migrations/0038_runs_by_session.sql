-- What a task cost includes the other runs of its sessions; without this each read of one task went
-- through every run there ever was: 4 ms with a year of work, many times for each event.
CREATE INDEX runs_session ON runs(session_ref) WHERE session_ref IS NOT NULL;

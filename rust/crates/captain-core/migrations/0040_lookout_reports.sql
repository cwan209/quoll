-- The last thing a job outside Quoll handed in for a lookout (protocol 1.121). It outlives
-- `lookout_pages`, which is emptied whenever all of it is to be judged anew.
CREATE TABLE lookout_reports (
  lookout_id TEXT PRIMARY KEY,
  at TEXT NOT NULL,
  body TEXT NOT NULL
);

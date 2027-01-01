-- Lookouts (protocol 1.117): pages watched for the person, and what was seen on them. The rows are
-- the wire objects; the columns beside them are what is searched by.
CREATE TABLE lookouts (
  id TEXT PRIMARY KEY,
  body TEXT NOT NULL
);
CREATE TABLE sightings (
  id TEXT PRIMARY KEY,
  lookout_id TEXT NOT NULL,
  seen_at TEXT NOT NULL,
  ask_id TEXT,
  body TEXT NOT NULL
);
CREATE INDEX sightings_lookout ON sightings(lookout_id, seen_at);

-- What the last look read, to tell whether the next one reads anything new. No events: it changes
-- every few minutes and is worth nothing once the next look is done.
CREATE TABLE lookout_pages (
  lookout_id TEXT PRIMARY KEY,
  looked_at TEXT,
  body TEXT NOT NULL
);

-- Reviews and suggestions store the text the interface needs. Original file contents are stored only in the changes table.
CREATE TABLE reviews (id TEXT PRIMARY KEY, record TEXT NOT NULL) STRICT;
CREATE TABLE suggestions (id TEXT PRIMARY KEY, record TEXT NOT NULL) STRICT;
CREATE TABLE schedules (place TEXT PRIMARY KEY, schedule TEXT NOT NULL, last INTEGER NOT NULL, client TEXT, through INTEGER NOT NULL) STRICT;
CREATE TABLE changes (
    suggestion TEXT NOT NULL REFERENCES suggestions(id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    target TEXT NOT NULL,
    shown TEXT NOT NULL,
    planned INTEGER NOT NULL,
    reported INTEGER NOT NULL,
    backed INTEGER NOT NULL,
    verified INTEGER NOT NULL,
    before BLOB,
    before_mode INTEGER,
    after BLOB,
    after_mode INTEGER,
    difference TEXT,
    new_folders INTEGER NOT NULL,
    folders TEXT,
    PRIMARY KEY (suggestion, path)
) STRICT;

CREATE TABLE IF NOT EXISTS ragnarok.mentorship (
    disciple_id integer PRIMARY KEY,
    mentor_id integer NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS ragnarok.mentorship_usage (
    char_id integer PRIMARY KEY,
    day integer NOT NULL,
    used_ticks integer NOT NULL
);

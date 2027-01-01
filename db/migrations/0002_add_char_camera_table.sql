CREATE TABLE IF NOT EXISTS ragnarok.char_camera (
    char_id integer PRIMARY KEY,
    outdoor_yaw integer NOT NULL,
    outdoor_pitch integer NOT NULL,
    outdoor_distance integer NOT NULL,
    indoor_yaw integer NOT NULL,
    indoor_pitch integer NOT NULL,
    indoor_distance integer NOT NULL,
    updated_at timestamp NOT NULL DEFAULT now()
);

ALTER TABLE ragnarok.char_camera OWNER TO ragnarok;

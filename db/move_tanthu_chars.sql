-- Run once by hand: the old tanthu cell (32,32) is blocked on the new terrain. Safe to re-run.
UPDATE ragnarok.char SET last_x = 162, last_y = 233 WHERE last_map = 'tanthu';
UPDATE ragnarok.char SET save_x = 162, save_y = 233 WHERE save_map = 'tanthu';

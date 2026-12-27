#!/bin/bash

psql -U postgres < /create_role.sql
psql -U ragnarok < /db/pg.sql
psql -U ragnarok < /db/alter_itemdb_add_script_compilation_result_column.sql
psql -U ragnarok < /db/add_char_camera.sql
psql -U ragnarok < /db/add_char_temporary_bonus_table.sql
psql -U ragnarok < /db/alter_login_user_pass_length.sql
psql -U ragnarok < /db/test_account.sql
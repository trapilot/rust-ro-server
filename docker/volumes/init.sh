#!/bin/bash

psql -U postgres < /create_role.sql
psql -U ragnarok < /db/pg.sql
for migration in /db/migrations/*.sql; do
    psql -U ragnarok < "$migration"
done
psql -U ragnarok < /db/test_account.sql
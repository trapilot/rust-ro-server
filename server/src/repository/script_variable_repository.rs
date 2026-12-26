use sqlx::Error;
use sqlx::postgres::PgQueryResult;

use crate::repository::model::script_variable_registry_model::{AccountRegNum, AccountRegStr, CharRegNum, CharRegStr, ServerRegStr};
use crate::repository::{PgRepository, ScriptVariableRepository};

const REG_KEY_MAX_CHARS: usize = 32;
const REG_STR_MAX_CHARS: usize = 254;
const MAPREG_VALUE_MAX_CHARS: usize = 255;

fn key_fits(table: &str, key: &str, index: u32) -> bool {
    let fits = key.chars().count() <= REG_KEY_MAX_CHARS;
    if !fits {
        error!("script variable save skipped, key longer than {REG_KEY_MAX_CHARS} chars: table={table} key={key} index={index}");
    }
    fits
}

fn truncate_value(table: &str, key: &str, index: u32, value: String, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value;
    }
    warn!("script variable value truncated to {max_chars} chars: table={table} key={key} index={index}");
    value.chars().take(max_chars).collect()
}

fn log_save_result(table: &str, key: &str, index: u32, result: Result<PgQueryResult, Error>) {
    if let Err(err) = result {
        error!("script variable save failed: table={table} key={key} index={index}: {err:?}");
    }
}

fn log_fetch_error(kind: &str, variable_name: &str, err: &Error) {
    if matches!(err, Error::RowNotFound) {
        debug!("{kind} fetch_one {variable_name}: not set");
    } else {
        error!("{kind} fetch_one {variable_name} {err:?}");
    }
}

impl ScriptVariableRepository for PgRepository {
    fn script_variable_char_num_save(&self, char_id: u32, key: String, index: u32, value: i32) {
        const TABLE: &str = "char_reg_num";
        if !key_fits(TABLE, &key, index) {
            return;
        }
        let result = self.runtime.block_on(async {
            sqlx::query(
                "INSERT INTO char_reg_num (char_id, key, index, value) VALUES ($1, $2, $3, $4) ON CONFLICT (char_id, key, index) DO \
                 UPDATE SET value = $4",
            )
            .bind(char_id as i32)
            .bind(&key)
            .bind(index as i32)
            .bind(value)
            .execute(self.pool())
            .await
        });
        log_save_result(TABLE, &key, index, result);
    }

    fn script_variable_char_str_save(&self, char_id: u32, key: String, index: u32, value: String) {
        const TABLE: &str = "char_reg_str";
        if !key_fits(TABLE, &key, index) {
            return;
        }
        let value = truncate_value(TABLE, &key, index, value, REG_STR_MAX_CHARS);
        let result = self.runtime.block_on(async {
            sqlx::query(
                "INSERT INTO char_reg_str (char_id, key, index, value) VALUES ($1, $2, $3, $4) ON CONFLICT (char_id, key, index) DO \
                 UPDATE SET value = $4",
            )
            .bind(char_id as i32)
            .bind(&key)
            .bind(index as i32)
            .bind(value)
            .execute(self.pool())
            .await
        });
        log_save_result(TABLE, &key, index, result);
    }

    fn script_variable_account_num_save(&self, account_id: u32, key: String, index: u32, value: i32) {
        const TABLE: &str = "global_acc_reg_num";
        if !key_fits(TABLE, &key, index) {
            return;
        }
        let result = self.runtime.block_on(async {
            sqlx::query(
                "INSERT INTO global_acc_reg_num (account_id, key, index, value) VALUES ($1, $2, $3, $4) ON CONFLICT (account_id, key, \
                 index) DO UPDATE SET value = $4",
            )
            .bind(account_id as i32)
            .bind(&key)
            .bind(index as i32)
            .bind(value)
            .execute(self.pool())
            .await
        });
        log_save_result(TABLE, &key, index, result);
    }

    fn script_variable_account_str_save(&self, account_id: u32, key: String, index: u32, value: String) {
        const TABLE: &str = "global_acc_reg_str";
        if !key_fits(TABLE, &key, index) {
            return;
        }
        let value = truncate_value(TABLE, &key, index, value, REG_STR_MAX_CHARS);
        let result = self.runtime.block_on(async {
            sqlx::query(
                "INSERT INTO global_acc_reg_str (account_id, key, index, value) VALUES ($1, $2, $3, $4) ON CONFLICT (account_id, key, \
                 index) DO UPDATE SET value = $4",
            )
            .bind(account_id as i32)
            .bind(&key)
            .bind(index as i32)
            .bind(value)
            .execute(self.pool())
            .await
        });
        log_save_result(TABLE, &key, index, result);
    }

    fn script_variable_server_num_save(&self, varname: String, index: u32, value: i32) {
        const TABLE: &str = "mapreg";
        if !key_fits(TABLE, &varname, index) {
            return;
        }
        let result = self.runtime.block_on(async {
            sqlx::query(
                "INSERT INTO mapreg (varname, index, value) VALUES ($1, $2, $3) ON CONFLICT (varname, index) DO UPDATE SET value = $3",
            )
            .bind(&varname)
            .bind(index as i32)
            .bind(format!("{value}"))
            .execute(self.pool())
            .await
        });
        log_save_result(TABLE, &varname, index, result);
    }

    fn script_variable_server_str_save(&self, varname: String, index: u32, value: String) {
        const TABLE: &str = "mapreg";
        if !key_fits(TABLE, &varname, index) {
            return;
        }
        let value = truncate_value(TABLE, &varname, index, value, MAPREG_VALUE_MAX_CHARS);
        let result = self.runtime.block_on(async {
            sqlx::query(
                "INSERT INTO mapreg (varname, index, value) VALUES ($1, $2, $3) ON CONFLICT (varname, index) DO UPDATE SET value = $3",
            )
            .bind(&varname)
            .bind(index as i32)
            .bind(value)
            .execute(self.pool())
            .await
        });
        log_save_result(TABLE, &varname, index, result);
    }

    fn script_variable_char_str_fetch_one(&self, char_id: u32, variable_name: String, index: u32) -> String {
        let char_reg_str: Result<CharRegStr, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, CharRegStr>("SELECT * FROM char_reg_str WHERE char_id = $1 AND key = $2 AND index = $3")
                .bind(char_id as i32)
                .bind(variable_name.clone())
                .bind(index as i32)
                .fetch_one(self.pool())
                .await
        });
        if let Err(err) = &char_reg_str {
            log_fetch_error("char_permanent", &variable_name, err);
        }
        char_reg_str.map_or(String::from(""), |res| res.value)
    }

    fn script_variable_char_num_fetch_one(&self, char_id: u32, variable_name: String, index: u32) -> i32 {
        let char_reg_num: Result<CharRegNum, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, CharRegNum>("SELECT * FROM char_reg_num WHERE char_id = $1 AND key = $2 AND index = $3")
                .bind(char_id as i32)
                .bind(variable_name.clone())
                .bind(index as i32)
                .fetch_one(self.pool())
                .await
        });
        if let Err(err) = &char_reg_num {
            log_fetch_error("char_permanent", &variable_name, err);
        }
        char_reg_num.map_or(0, |res| res.value)
    }

    fn script_variable_account_str_fetch_one(&self, account_id: u32, variable_name: String, index: u32) -> String {
        let account_reg_str: Result<AccountRegStr, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, AccountRegStr>("SELECT * FROM global_acc_reg_str WHERE account_id = $1 AND key = $2 AND index = $3")
                .bind(account_id as i32)
                .bind(variable_name.clone())
                .bind(index as i32)
                .fetch_one(self.pool())
                .await
        });
        if let Err(err) = &account_reg_str {
            log_fetch_error("account_permanent", &variable_name, err);
        }
        account_reg_str.map_or(String::from(""), |res| res.value)
    }

    fn script_variable_account_num_fetch_one(&self, account_id: u32, variable_name: String, index: u32) -> i32 {
        let account_reg_num: Result<AccountRegNum, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, AccountRegNum>("SELECT * FROM global_acc_reg_num WHERE account_id = $1 AND key = $2 AND index = $3")
                .bind(account_id as i32)
                .bind(variable_name.clone())
                .bind(index as i32)
                .fetch_one(self.pool())
                .await
        });
        if let Err(err) = &account_reg_num {
            log_fetch_error("account_permanent", &variable_name, err);
        }
        account_reg_num.map_or(0, |res| res.value)
    }

    fn script_variable_server_str_fetch_one(&self, variable_name: String, index: u32) -> String {
        let server_reg: Result<ServerRegStr, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, ServerRegStr>("SELECT * FROM mapreg WHERE varname = $1 AND index = $2")
                .bind(variable_name.clone())
                .bind(index as i32)
                .fetch_one(self.pool())
                .await
        });
        if let Err(err) = &server_reg {
            log_fetch_error("server_permanent", &variable_name, err);
        }
        server_reg.map_or(String::from(""), |res| res.value)
    }

    fn script_variable_server_num_fetch_one(&self, variable_name: String, index: u32) -> i32 {
        let server_reg: Result<ServerRegStr, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, ServerRegStr>("SELECT * FROM mapreg WHERE varname = $1 AND index = $2")
                .bind(variable_name.clone())
                .bind(index as i32)
                .fetch_one(self.pool())
                .await
        });
        if let Err(err) = &server_reg {
            log_fetch_error("server_permanent", &variable_name, err);
        }
        server_reg.map_or(0, |res| res.value.parse::<i32>().unwrap_or(0))
    }

    fn script_variable_char_str_fetch_all(&self, char_id: u32, variable_name: String) -> Vec<(u32, String)> {
        let char_reg_str: Result<Vec<CharRegStr>, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, CharRegStr>("SELECT * FROM char_reg_str WHERE char_id = $1 AND key = $2")
                .bind(char_id as i32)
                .bind(variable_name.clone())
                .fetch_all(self.pool())
                .await
        });
        if char_reg_str.is_err() {
            error!(
                "char_permanent fetch_all string {} {:?}",
                variable_name,
                char_reg_str.as_ref().err().unwrap()
            );
        }
        char_reg_str
            .as_ref()
            .map_or(vec![], |rows| rows.iter().map(|r| (r.index as u32, r.value.clone())).collect())
    }

    fn script_variable_char_num_fetch_all(&self, char_id: u32, variable_name: String) -> Vec<(u32, i32)> {
        let char_reg_num: Result<Vec<CharRegNum>, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, CharRegNum>("SELECT * FROM char_reg_num WHERE char_id = $1 AND key = $2 ")
                .bind(char_id as i32)
                .bind(variable_name.clone())
                .fetch_all(self.pool())
                .await
        });
        if char_reg_num.is_err() {
            error!(
                "char_permanent fetch_all number {} {:?}",
                variable_name,
                char_reg_num.as_ref().err().unwrap()
            );
        }
        char_reg_num
            .as_ref()
            .map_or(vec![], |rows| rows.iter().map(|r| (r.index as u32, r.value)).collect())
    }

    fn script_variable_account_str_fetch_all(&self, account_id: u32, variable_name: String) -> Vec<(u32, String)> {
        let account_reg_str: Result<Vec<AccountRegStr>, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, AccountRegStr>("SELECT * FROM global_acc_reg_str WHERE account_id = $1 AND key = $2")
                .bind(account_id as i32)
                .bind(variable_name.clone())
                .fetch_all(self.pool())
                .await
        });
        if account_reg_str.is_err() {
            error!(
                "account_permanent fetch_all string {} {:?}",
                variable_name,
                account_reg_str.as_ref().err().unwrap()
            );
        }
        account_reg_str
            .as_ref()
            .map_or(vec![], |rows| rows.iter().map(|r| (r.index as u32, r.value.clone())).collect())
    }

    fn script_variable_account_num_fetch_all(&self, account_id: u32, variable_name: String) -> Vec<(u32, i32)> {
        let account_reg_num: Result<Vec<AccountRegNum>, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, AccountRegNum>("SELECT * FROM global_acc_reg_num WHERE account_id = $1 AND key = $2")
                .bind(account_id as i32)
                .bind(variable_name.clone())
                .fetch_all(self.pool())
                .await
        });
        if account_reg_num.is_err() {
            error!(
                "account_permanent fetch_all number {} {:?}",
                variable_name,
                account_reg_num.as_ref().err().unwrap()
            );
        }
        account_reg_num
            .as_ref()
            .map_or(vec![], |rows| rows.iter().map(|r| (r.index as u32, r.value)).collect())
    }

    fn script_variable_server_str_fetch_all(&self, variable_name: String) -> Vec<(u32, String)> {
        let server_reg: Result<Vec<ServerRegStr>, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, ServerRegStr>("SELECT * FROM mapreg WHERE varname = $1")
                .bind(variable_name.clone())
                .fetch_all(self.pool())
                .await
        });
        if server_reg.is_err() {
            error!(
                "server_permanent fetch_all string {} {:?}",
                variable_name,
                server_reg.as_ref().err().unwrap()
            );
        }
        server_reg
            .as_ref()
            .map_or(vec![], |rows| rows.iter().map(|r| (r.index as u32, r.value.clone())).collect())
    }

    fn script_variable_server_num_fetch_all(&self, variable_name: String) -> Vec<(u32, i32)> {
        let server_reg: Result<Vec<ServerRegStr>, Error> = self.runtime.block_on(async {
            sqlx::query_as::<_, ServerRegStr>("SELECT * FROM mapreg WHERE varname = $1")
                .bind(variable_name.clone())
                .fetch_all(self.pool())
                .await
        });
        if server_reg.is_err() {
            error!(
                "server_permanent fetch_all number {} {:?}",
                variable_name,
                server_reg.as_ref().err().unwrap()
            );
        }
        server_reg.as_ref().map_or(vec![], |rows| {
            rows.iter()
                .map(|r| (r.index as u32, r.value.clone().parse::<i32>().unwrap_or(0_i32)))
                .collect()
        })
    }
}

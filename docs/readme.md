# Usage
## SQLite
Para usar diesel usa la flag --migration-dir migrations/sqlite

Para hacer toda la base de datos se hace:
```bash
diesel migration run --migration-dir migrations/sqlite
```

Y Para rehacer toda la base de datos se haría:
```bash
diesel migration revert --all --migration-dir migrations/sqlite && diesel migration run --migration-dir migrations/sqlite
```

Después de tener la base de datos ejecuta [Common execution](#common-execution)

## Odoo
Debes tener una instancia de Odoo corriendo con los módulos de Proyectos y Partes de horas (`project` y `hr_timesheet`) instalados, y configurar la conexión en `config.toml` (ver [Configurations](#configurations)).

Después ejecuta [Common execution](#common-execution)

## Common execution
```bash
cargo run -p cli -- --config-path=./../config.toml record
```

# Configurations
## Storage
### SQLite
```toml
[storage]

[storage.sqlite]
database_url = "./../testing.db"
```

### Odoo
```toml
[storage]

[storage.odoo]
url = "http://url"
db = "db_name"
username = "db_user"
token = "db_token"
```
# Расписание 19

Приложение и виджет рабочего стола Android для просмотра расписания уроков **Гимназии №19 (Казань)**, а также лёгкий бэкенд-парсер на Cloudflare Workers.

> Скачать готовый APK можно в разделе [**Releases**](../../releases).

## Структура репозитория

- [`parser/`](parser/) — **Cloudflare Worker (Rust, `wasm32-unknown-unknown`)**. Объединяет статические HTML-таблицы (`Windows-1251`) с живыми JSON-эндпоинтами замен, звонков, освобождений классов и переносов кабинетов.
- [`android/`](android/) — **Android-приложение и виджет (Kotlin, XML, Material 3)**. Без Jetpack Compose (~1.8 МБ), с поддержкой Dynamic Color, светлой/тёмной темы, выбора всей учебной недели (Пн–Сб) и двухконтурного обновления (`WorkManager` + `AlarmManager`).

## Локальная сборка и деплой

### Бэкенд (`parser/`)

Требуются `rustup target add wasm32-unknown-unknown` и `cargo install worker-build`:

```bash
cd parser
cargo test
cargo clippy --all-targets
worker-build --release
npx wrangler deploy
```

### Android (`android/`)

Требуются JDK 17 и Android SDK (API 35):

```bash
cd android
./gradlew test
./gradlew assembleRelease
```

Итоговый APK создаётся по пути `android/app/build/outputs/apk/release/Gymn19Schedule-v<versionName>.apk`.

## Лицензия

[MIT](LICENSE)

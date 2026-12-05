# Расписание 19

Приложение и виджет рабочего стола Android для просмотра расписания уроков **Гимназии №19 (Казань)**, а также лёгкий бэкенд-парсер на Cloudflare Workers.

> Скачать готовый APK можно в разделе [**Releases**](https://github.com/seven7sas/gymn19-schedule/releases).

## Возможности

- **Полная учебная неделя (Пн–Сб)** в приложении и прямо в виджете с автопереключением на завтра после окончания последнего урока.
- **Явные отмены и причины освобождения** (перечёркнутые отменённые уроки, бейдж «Отмена», баннер причины освобождения класса).
- **Фильтр подгрупп («Мои подгруппы»)** — выбор своей подгруппы для каждой пары предметов/кабинетов.
- **Справочник «Где сейчас?» и свободные кабинеты** — поиск расписания любого учителя и список свободных кабинетов по урокам.
- **Таймер до звонка в шторке уведомлений** — системный обратный отсчёт на базе `AlarmManager` без `ForegroundService`.
- **Material You и адаптация под темы ОС** — Dynamic Color, системные радиусы виджета (`v31`), светлая/тёмная тема.
- **Автообновление APK** из GitHub Releases.

## Структура репозитория

- [`parser/`](parser/) — **Cloudflare Worker (Rust, `wasm32-unknown-unknown`)**. Эндпоинты: `/api/classes`, `/api/schedule`, `/api/teachers`, `/api/teacher`, `/api/free-rooms`.
- [`android/`](android/) — **Android-приложение и виджет (Kotlin, XML, Material 3)**.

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

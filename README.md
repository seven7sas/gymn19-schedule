# Расписание 19

Приложение и виджет рабочего стола для просмотра расписания уроков **Гимназии №19 (Казань)** на Android и iOS, а также лёгкий бэкенд-парсер на Cloudflare Workers.

> Скачать готовый APK (Android) или `Gymn19.scriptable` (iOS) можно в разделе [**Releases**](https://github.com/seven7sas/gymn19-schedule/releases).

## Возможности

- **Полная учебная неделя (Пн–Сб)** в приложении и прямо в виджете с автопереключением на завтра после окончания последнего урока.
- **Явные отмены и причины освобождения** (перечёркнутые отменённые уроки, бейдж «Отмена», баннер причины освобождения класса).
- **Справочник «Где сейчас?» и свободные кабинеты** — поиск расписания любого учителя и список свободных кабинетов по урокам.
- **Уведомления о заменах** — с выбором отдельного класса для отслеживания, отменах и коротких звонках.
- **Таймер до звонка в шторке уведомлений** (Android) — системный обратный отсчёт на базе `AlarmManager`.
- **Material You и адаптация под темы ОС** (Android) / **палитры и тёмная тема** (iOS).
- **Автообновление** (APK из GitHub Releases / ядро Scriptable из репозитория).

## Структура репозитория

- [`parser/`](parser/) — **Cloudflare Worker (Rust, `wasm32-unknown-unknown`)**. Эндпоинты: `/api/classes`, `/api/schedule`, `/api/teachers`, `/api/teacher`, `/api/free-rooms`.
- [`android/`](android/) — **Android-приложение и виджет (Kotlin, XML, Material 3)**.
- [`ios/`](ios/) — **iOS-приложение и виджет для Scriptable (`gymn19-core.js`, `loader.js`, `Gymn19.scriptable`)**.

## Установка на iOS (Scriptable)

1. Установите бесплатное приложение [**Scriptable**](https://apps.apple.com/app/scriptable/id1405459188) из App Store.
2. Скачайте файл [**Gymn19.scriptable**](https://raw.githubusercontent.com/seven7sas/gymn19-schedule/master/ios/Gymn19.scriptable) (или из раздела [**Releases**](https://github.com/seven7sas/gymn19-schedule/releases)) → нажмите **«Поделиться» → «Scriptable»**.
3. Один раз запустите скрипт **«Расписание 19»**, выберите свой класс во вкладке **«Настройки»** и добавьте виджет Scriptable на рабочий стол (маленький / средний / большой).
4. Скрипт обновляется автоматически раз в 12 часов, а также вручную через кнопку **«Проверить обновления»** в настройках.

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

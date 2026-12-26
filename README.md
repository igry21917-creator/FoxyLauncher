# FoxyLauncher

Лаунчер Minecraft для Windows x64 с профилями, редактором скинов, сборками, схематиками и 3D-маскотом. Интерфейс построен на TypeScript и Three.js, ядро написано на Rust и использует Tauri v2.

[Скачать установщик для Windows](https://github.com/igry21917-creator/FoxyLauncher/releases/latest) · [FoxyLauncher Hub](https://foxy-web-alpha.vercel.app)

[Code signing policy](CODE_SIGNING.md) · [Конфиденциальность](PRIVACY.md) · [Выпуск через GitHub Actions](SIGNING.md)

## Установка

Если у вас 0.1.2 или более ранняя версия, установите 0.1.3 вручную. Новые версии появятся в лаунчере с предложением «Скачать и установить». Проверить обновления можно и в настройках.

1. В последнем релизе скачайте файл `FoxyLauncher_*_x64-setup.exe`.
2. Запустите установщик. Для интерфейса нужен Microsoft Edge WebView2 Runtime.
3. Откройте FoxyLauncher перед первой установкой сборки из Hub. Лаунчер обрабатывает ссылки `foxylauncher://`.

## Сборка из исходников

На Windows установите Node.js 22.12+ или 24+, Rust с MSVC, Visual Studio Build Tools с компонентами C++ и WebView2 Runtime.

```powershell
npm ci
npm run tauri dev
```

Для проверки интерфейса без Tauri выполните `npm run dev`. Для проверки ядра и выпуска установщика используйте команды из корня репозитория.

```powershell
cargo test --manifest-path src-tauri/Cargo.toml --locked
npm run tauri build -- --bundles nsis -- --locked
```

По умолчанию установщик появится в `src-tauri/target/release/bundle/nsis/`. В сборку входят рабочие модели персонажей, иконки, стандартный скин, шрифт и данные для локального поиска городов.

Для собственного сервиса друзей смотрите [FRIENDS.md](FRIENDS.md). При сборке можно задать `FOXY_PROJECT_URL` и `FOXY_PUBLISHABLE_KEY`. Используйте только публичный ключ проекта. Подробнее о выпуске и проверке обновлений в [RELEASE-SECURITY.md](RELEASE-SECURITY.md).

## Лицензия

Код FoxyLauncher распространяется по [GNU GPL версии 3](LICENSE) (GPL-3.0-only). Условия сторонних компонентов и данных приведены в [THIRD-PARTY](THIRD-PARTY/).

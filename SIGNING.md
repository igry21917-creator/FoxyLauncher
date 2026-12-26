# Подпись Windows-релиза

[Windows release](https://github.com/FoxyDevStudio/FoxyLauncher/actions/workflows/windows-release.yml) собирает лаунчер и NSIS-установщик на Windows x64. До подключения SignPath Foundation установщик с подписью Tauri можно подготовить вручную. Для автоматической публикации из workflow также требуется Authenticode через SignPath.

## Проверка сборки

Выберите **Actions → Windows release → Run workflow → main**. Ручной запуск проверяет версии из package.json, Cargo.toml и tauri.conf.json, собирает оба EXE и проверяет их метаданные. По умолчанию он не подписывает файлы и не публикует релиз. Публичные параметры друзей берутся из переменных репозитория `FOXY_PROJECT_URL` и `FOXY_PUBLISHABLE_KEY`.

Для создания пакета обновления выберите `prepare_update` при запуске из main. Workflow использует секрет `TAURI_SIGNING_PRIVATE_KEY`, подписывает установщик и проверяет его встроенным открытым ключом. Скачайте артефакт `verified-installer-…`. Перед ручной публикацией проверьте версию и содержимое по [инструкции](RELEASE-SECURITY.md). Режим не вызывает SignPath и не публикует релиз.

## Однократная настройка после одобрения

1. Включите MFA на GitHub и в SignPath. Укажите адрес репозитория `https://github.com/FoxyDevStudio/FoxyLauncher`. Подключите [GitHub.com как доверенную систему сборки](https://docs.signpath.io/trusted-build-systems/github) в организации и проекте. Если потребуется приложение SignPath, предоставьте доступ только к этому репозиторию.
2. В SignPath создайте две [конфигурации артефактов](https://docs.signpath.io/artifact-configuration/examples) с точными идентификаторами `launcher` и `installer`. Вставьте соответственно [launcher.xml](.github/signpath/launcher.xml) и [installer.xml](.github/signpath/installer.xml). Каждая конфигурация проверяет имя продукта и версию одного EXE внутри ZIP. Параметр `version` передаёт workflow.
3. Выберите политику выпуска с сертификатом Foundation, проверкой происхождения сборки, временной меткой и ручным подтверждением. Разрешите обе конфигурации. Ограничьте источники этим репозиторием, workflow и тегами версий. Назначьте владельца утверждающим, а отдельному CI-пользователю дайте только Submitter.
4. В [Actions secrets](https://github.com/FoxyDevStudio/FoxyLauncher/settings/secrets/actions) создайте `SIGNPATH_API_TOKEN` с токеном Submitter. В [Actions variables](https://github.com/FoxyDevStudio/FoxyLauncher/settings/variables/actions) заполните `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG` и `SIGNPATH_SIGNING_POLICY_SLUG` из панели SignPath. Не добавляйте приватные ключи или токен в файлы проекта.
5. Защитите ветку main и теги выпуска от перезаписи. Перед подтверждением сверьте commit SHA, репозиторий, версию и артефакт в SignPath. [Правила фонда](https://signpath.org/terms) требуют одобрения человеком.

## Выпуск

Обновите версии в package.json, package-lock.json, src-tauri/Cargo.toml, src-tauri/Cargo.lock и src-tauri/tauri.conf.json. После проверки и отправки изменений в main создайте новый тег в публичном репозитории лаунчера.

```powershell
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
git tag "v$version"
git push origin "refs/tags/v$version"
```

Workflow отправит два последовательных запроса на подпись. Подтвердите первый для `foxy-launcher.exe`, затем второй для `FoxyLauncher-setup.exe`. Ожидание каждого запроса ограничено 90 минутами. Для повтора после тайм-аута выберите **Re-run all jobs** и проверьте новые запросы.

После проверки двух подписей Windows, подписи Tauri и SHA-256 появится GitHub Release с установщиком и обоими манифестами `latest-v2.json` и `latest.json`. Если релиз создан вручную через GitHub, событие published также запускает проверку. Workflow не заменяет существующие EXE. Создание тега до релиза позволяет избежать пустой страницы загрузки.

Проверьте [скачивание через Hub](https://foxy-web-alpha.vercel.app/download) и свойства цифровой подписи скачанного файла. В [политике подписи](CODE_SIGNING.md) указаны роли и статус программы.

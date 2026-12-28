# Подключить свою программу к Axel Keys

[English below](#connect-your-program-to-axel-keys)

Панель, островок, виджет: любая программа для Windows может показывать, что Axel Keys исправила слово и включена ли она. Код для этого не нужен, хватает сигнала из этого файла. Axel Keys при этом остаётся отдельной программой.

## Условия

Подключиться можно бесплатно и без отдельного разрешения, если выполнено всё ниже.

**Axel Keys видно, и видно, чья она**

1. **Свой раздел.** В настройках есть отдельный раздел или вкладка «Axel Keys» с названием, значком и подписью «Автор: Axel». Не строчка внизу другого раздела.
2. **Кнопки со ссылками.** В этом разделе четыре отдельные кнопки: «Скачать», «Сайт», «Telegram», «TikTok».
3. **README и сайт.** В README и на сайте программы, если он есть, написано, что она работает с Axel Keys, с именем автора и теми же ссылками.
4. **Описание выпуска.** Там, где вы рассказываете об интеграции, есть название Axel Keys и ссылка.

**Не выдавать за своё**

5. Не писать и не намекать, что исправление текста сделали вы или что оно встроено в вашу программу.
6. Не менять название и значок Axel Keys и не писать, что автор Axel Keys участвует в вашем проекте или рекомендует его, если он этого не говорил.
7. Код, модели и словари не копировать. Для них действует [LICENSE](LICENSE).

**Честная установка**

8. Скачивать только официальный установщик с [страницы выпусков](https://github.com/axelsadovv/Axel-Keys/releases/latest). Не вшивать его в свой файл, не менять и не выкладывать у себя.
9. Ставить Axel Keys только с согласия человека: отдельный вопрос, без заранее поставленной галочки.
10. Показ исправлений можно выключить.

Если условия нарушены, пользоваться названием и значком Axel Keys и писать «Работает с Axel Keys» нельзя.

**Упоминание у нас.** Условия выше обязательны для всех, но сами по себе не дают упоминания в Axel Keys, на сайте или в канале. Это автор решает отдельно. Хотите взаимный пиар? Напишите и пришлите ссылку на программу, сборку для проверки и ваши каналы.

## Ссылки для кнопок

| Кнопка | Адрес |
|---|---|
| Скачать | https://github.com/axelsadovv/Axel-Keys/releases/latest/download/AxelKeysSetup.exe |
| Сайт | https://axelsadovv.github.io/axelkeys/ |
| Telegram | https://t.me/AxelTech9 |
| TikTok | https://www.tiktok.com/@axelsadov |
| Код | https://github.com/axelsadovv/Axel-Keys |

Значок: [icon.png](https://axelsadovv.github.io/axelkeys/icon.png).

## Сигнал

Работает в Windows, начиная с Axel Keys 1.9.4. Это обычные сообщения Windows с одним числом. Текста в них нет и не будет.

**Событие:** `RegisterWindowMessage("AxelKeys.Event.v1")`. Axel Keys рассылает его всем окнам, число лежит в `wParam`, `lParam` всегда 0.

| wParam | Что значит |
|---|---|
| 1 | исправлена опечатка |
| 2 | исправлена раскладка |
| 3 | исправлены пробелы |
| 4 | другое: запятые, большие буквы, окончания |
| 10 | Axel Keys включена |
| 11 | на паузе |
| 12 | Axel Keys закрывается, или сигнал выключен в её настройках |

**Запрос:** `RegisterWindowMessage("AxelKeys.Query.v1")`, отправка `PostMessage(HWND_BROADCAST, запрос, 0, 0)`. Axel Keys ответит событием 10 или 11. Нет ответа секунду: она не запущена, или сигнал выключен.

- Незнакомые числа пропускайте: новые могут добавиться, старые не поменяются.
- Нужно обычное окно верхнего уровня, можно невидимое. Окно с родителем `HWND_MESSAGE` рассылку не получает.
- Если ваша программа запущена от администратора, разрешите событие через `ChangeWindowMessageFilterEx`.
- Если Axel Keys завершили принудительно, 12 не придёт. Время от времени повторяйте запрос.
- При быстрой печати событий много: показывайте их без очереди.

Управлять программой через сигнал пока нельзя, только слушать. Вопросы пишите в [Issues](https://github.com/axelsadovv/Axel-Keys/issues).

---

# Connect your program to Axel Keys

A bar, an island, a widget: any Windows program can show that Axel Keys has corrected a word and whether it is on. No code of ours is needed, only the signal described here. Axel Keys stays a separate program.

## Conditions

You may connect free of charge and without asking, as long as all of this is met.

1. **A section of its own.** Your settings have a separate “Axel Keys” section or tab with the name, the icon and “By Axel”, not a line at the bottom of another section.
2. **Buttons with links.** That section has four separate buttons: Download, Website, Telegram, TikTok (addresses in the table above).
3. Your README, and your website if you have one, say that the program works with Axel Keys, with the author's name and the same links.
4. Wherever you announce the integration, Axel Keys is named and linked.
5. Do not say or suggest that the correction of text is your work or built into your program.
6. Do not change the name or the icon, and do not claim that the author of Axel Keys takes part in your project or recommends it unless he has said so.
7. Do not copy the code, the models or the dictionaries: [LICENSE](LICENSE) applies to them.
8. Download only the official setup from the [releases page](https://github.com/axelsadovv/Axel-Keys/releases/latest). Do not embed it in your file, change it or host it yourself.
9. Install Axel Keys only with the person's consent: a question of its own, nothing ticked beforehand.
10. Showing the corrections can be switched off.

If the conditions are broken, you may not use the name and the icon of Axel Keys or say “Works with Axel Keys”.

Meeting them does not by itself earn a mention in Axel Keys, on its website or in its channel: the author decides that separately. For mutual promotion, write to him with a link to the program, a build to try and your channels.

## The signal

Windows, Axel Keys 1.9.4 and later. Ordinary Windows messages with one number; there is no text in them.

**Event:** `RegisterWindowMessage("AxelKeys.Event.v1")`, posted to every window, the number in `wParam`, `lParam` always 0: 1 a slip, 2 the layout, 3 spaces, 4 anything else (commas, capitals, endings), 10 on, 11 paused, 12 closing or the signal is switched off.

**Query:** `RegisterWindowMessage("AxelKeys.Query.v1")`, sent with `PostMessage(HWND_BROADCAST, query, 0, 0)`. The answer is 10 or 11; a second of silence means that Axel Keys is not running or its signal is off.

Skip numbers you do not know. Use an ordinary top-level window (it may be hidden), not a child of `HWND_MESSAGE`. If you run as administrator, allow the event with `ChangeWindowMessageFilterEx`. After a forced exit 12 does not come, so repeat the query now and then. The signal can only be listened to, not used to control the program.

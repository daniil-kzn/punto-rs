## Данные распознавания

Файлы `data/frequency.txt`, `data/grams.bin` и `tests/samples.txt` основаны на
[FrequencyWords 2018](https://github.com/hermitdave/FrequencyWords) (Hermit Dave)
и [OpenSubtitles](https://www.opensubtitles.org/) через [OPUS](https://opus.nlpl.eu/OpenSubtitles2018.php).
Условия использования исходных данных и адаптированных списков и таблиц
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

Отобраны слова из строчных букв соответствующего алфавита. Для первых 150 000
уникальных слов каждого языка частоты переведены в логарифмическую шкалу.
По ним рассчитаны группы из 2–4 символов с учётом границ слов. Для оценки
выбраны слова из двух диапазонов рангов, включая отдельный диапазон за
пределами обучающего списка.

Чтобы повторить подготовку, сохраните
[en_full.txt](https://raw.githubusercontent.com/hermitdave/FrequencyWords/master/content/2018/en/en_full.txt)
и [ru_full.txt](https://raw.githubusercontent.com/hermitdave/FrequencyWords/master/content/2018/ru/ru_full.txt)
в отдельном каталоге под именами `en.txt` и `ru.txt`. Выполните
`python3 tools/model.py /путь/к/каталогу`. Скрипт проверяет контрольные суммы.
Для сборки и запуска повторная загрузка не требуется.

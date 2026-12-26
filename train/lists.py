"""Build yo.tsv (words with one ё reading) and forced.tsv (misspellings with one right answer)."""
import re, sys

raw, out = sys.argv[1:3]
fold = lambda w: w.lower().replace("ё", "е")
vocab = {l.split("\t")[0] for l in open(out + "/vocab.tsv", encoding="utf-8")}
valid = {l.rstrip("\n") for l in open(out + "/valid.txt", encoding="utf-8")}

yo = {}
for line in open(raw + "/yo_safe.txt", encoding="utf-8"):
    line = line.split("#")[0].strip()
    if not line:
        continue
    m = re.match(r"^([^()]+)(?:\(([^)]*)\))?$", line)
    if not m:
        continue
    for end in (m[2].split("|") if m[2] is not None else [""]):
        w = (m[1] + end).lower()
        if "ё" in w and "_" not in w:
            yo[fold(w)] = w
yo = {k: v for k, v in yo.items() if k in valid or k in vocab}
with open(out + "/yo.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.writelines(f"{k}\t{v}\n" for k, v in sorted(yo.items()))

FORCED = """
незнаю не знаю|незнаем не знаем|незнает не знает|незнаешь не знаешь|незнал не знал|незнала не знала|незнали не знали
немогу не могу|неможет не может|неможем не можем|неможешь не можешь|нехочу не хочу|нехочет не хочет|нехочешь не хочешь
небыло не было|небудет не будет|небуду не буду|небудем не будем|небыл не был|небыла не была|нету нету|неочень не очень
непонял не понял|непоняла не поняла|непонимаю не понимаю|непомню не помню|неработает не работает|нетак не так|ненадо не надо
ненужно не нужно|нестоит не стоит|неполучается не получается|неполучится не получится|невижу не вижу|невидел не видел
вообщем в общем|вобщем в общем|вобще вообще|воще вообще|всмысле в смысле|впринципе в принципе|вконце в конце|вначале в начале
врятли вряд ли|врядли вряд ли|наврядли навряд ли|наврятли навряд ли|какбудто как будто|какбы как бы|темболее тем более
потомучто потому что|потомушто потому что|потомушта потому что|почемуто почему-то|какойто какой-то|какаято какая-то|какието какие-то
ктото кто-то|чтото что-то|гдето где-то|когдато когда-то|както как-то|кудато куда-то|какогото какого-то|какуюто какую-то
чтонибудь что-нибудь|ктонибудь кто-нибудь|гденибудь где-нибудь|какнибудь как-нибудь|когданибудь когда-нибудь|какойнибудь какой-нибудь
чтолибо что-либо|ктолибо кто-либо|изза из-за|изпод из-под|всетаки всё-таки|всеравно всё равно|всёравно всё равно|потвоему по-твоему
помоему по-моему|понашему по-нашему|поэтому поэтому|поидее по идее|повидимому по-видимому|порусски по-русски|поанглийски по-английски
извени извини|извените извините|извеняюсь извиняюсь|пожалуста пожалуйста|пожалуйсто пожалуйста|пожайлуста пожалуйста|пажалуста пожалуйста
здраствуйте здравствуйте|здраствуй здравствуй|здраствуте здравствуйте|сдраствуйте здравствуйте|сдесь здесь|зделать сделать|зделал сделал|зделаю сделаю
зделай сделай|сдеся здесь|будующий будущий|будующего будущего|будующем будущем|следущий следующий|следущая следующая|следущий следующий|следущем следующем
следуйщий следующий|учавствовать участвовать|учавствую участвую|учавствует участвует|чуство чувство|чуствую чувствую|чуствует чувствует|чуствуешь чувствуешь
что-бы чтобы|штобы чтобы|штоб чтоб|тоесть то есть|тобиш то бишь|тоисть то есть|тогда-же тогда же|так-же также|тоже-самое то же самое
агенство агентство|програма программа|програму программу|програмы программы|програмист программист|колличество количество|количесто количество
интерестно интересно|интиресно интересно|интересно интересно|прийдется придётся|прийдёт придёт|прийдет придёт|прийду приду|прийдут придут
придти прийти|ихний ихний|симпотичный симпатичный|симпотичная симпатичная|координально кардинально|компания компания|кампания кампания
девченка девчонка|девченки девчонки|извесно известно|извесный известный|кажеться кажется|нравиться нравиться|случаеться случается
досвидания до свидания|досвиданья до свидания|спосибо спасибо|спасиба спасибо|спс спс|пачему почему|патаму потому|потаму потому|чтоже что же
ложить ложить|вкурсе в курсе|впорядке в порядке|вобщем-то в общем-то|вручную вручную|наконецто наконец-то|приэтом при этом|причем причём
вовремя вовремя|воколо около|еслиб если б|еслибы если бы|чтоли что ли|точтоли то ли|можетбыть может быть|можетбыт может быть|каконечно конечно
конешно конечно|канешно конечно|скушно скучно|нармально нормально|нормально нормально|обьяснить объяснить|обьясни объясни|обьект объект|обьем объём
подьезд подъезд|подьем подъём|сьесть съесть|сьел съел|обьявление объявление|сьемка съёмка|сьездить съездить|субьект субъект|обезательно обязательно
обязатильно обязательно|иногда иногда|расчитать рассчитать|расчитывать рассчитывать|расчитываю рассчитываю|расчитывает рассчитывает|рассчет расчёт|рассчёт расчёт
""" + """
teh the|becuase because|becasue because|beacuse because|recieve receive|recieved received|recieves receives|reciept receipt|definately definitely
definatly definitely|defiantly definitely|seperate separate|seperately separately|seperated separated|occured occurred|occuring occurring|occurence occurrence
untill until|wich which|whcih which|alot a lot|aswell as well|infact in fact|noone no one|eachother each other|incase in case|thankyou thank you
dont don't|didnt didn't|doesnt doesn't|isnt isn't|arent aren't|wasnt wasn't|werent weren't|cant can't|couldnt couldn't|wouldnt wouldn't|shouldnt shouldn't
havent haven't|hasnt hasn't|hadnt hadn't|im i'm|ive i've|youre you're|theyre they're|theyve they've|youve you've|weve we've|thats that's|whats what's
heres here's|theres there's|lets let's|wont won't|adress address|adresses addresses|begining beginning|beleive believe|beleived believed|calender calendar
collegue colleague|comittee committee|commited committed|concious conscious|enviroment environment|enviroments environments|existance existence|freind friend
freinds friends|goverment government|gaurd guard|grammer grammar|happend happened|immediatly immediately|independant independent|knowlege knowledge
maintainance maintenance|neccessary necessary|necesary necessary|neccesary necessary|occassion occasion|occassionally occasionally|paramter parameter|paramters parameters
persistant persistent|posession possession|prefered preferred|privilage privilege|publically publicly|realy really|refered referred|relevent relevant
responsability responsibility|shoud should|shold should|succesful successful|succesfully successfully|successfull successful|suprise surprise|suprised surprised
tommorow tomorrow|tommorrow tomorrow|tomorow tomorrow|truely truly|wierd weird|writting writing|waht what|taht that|thier their|adn and|nto not|jsut just|liek like
lenght length|heigth height|widht width|arguement argument|arguements arguments|alredy already|allready already|accross across|agian again|diffrent different
""".replace("\n", "|")
seen = {}
for part in re.split(r"[|\n]+", FORCED):
    part = part.strip()
    if not part:
        continue
    a, _, b = part.partition(" ")
    if not b or fold(a) == fold(b):
        continue
    if a in vocab and a in ("cant", "wont", "lets", "im", "defiantly"):
        pass
    if " " not in b and fold(b) not in vocab:
        print("not in vocabulary:", a, "->", b)
        continue
    seen[fold(a)] = b
with open(out + "/forced.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.writelines(f"{k}\t{v}\n" for k, v in sorted(seen.items()))
print("yo", len(yo), "forced", len(seen))

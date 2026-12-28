pub const SETS: usize = 10;
pub fn trouble()->Option<String>{Some(crate::host::get().sound).filter(|s|!s.is_empty())}
/// The names of the sets, in the order of the file.
pub fn names() -> [(&'static str, &'static str); SETS] {
    use crate::tr;
    [
        (tr("Сочная", "Thock"), tr("Глухой и плотный удар", "Dull and full")),
        (tr("Механика", "Mechanical"), tr("Запись клавиатуры Cherry", "A recorded Cherry keyboard")),
        (tr("Кремовая", "Cream"), tr("Гладкая, без звона", "Smooth, no ringing")),
        (tr("Щёлкающая", "Clicky"), tr("Звонкий щелчок на каждой клавише", "A bright click on every key")),
        (tr("Глубокая", "Deep"), tr("Низкая и тяжёлая", "Low and heavy")),
        (tr("Печатная машинка", "Typewriter"), tr("Запись настоящей машинки", "A recorded typewriter")),
        (tr("Чёткая", "Crisp"), tr("Короткая и сухая", "Short and dry")),
        (tr("Кнопка", "Button"), tr("Как хороший переключатель", "Like a good switch")),
        (tr("Тихая", "Quiet"), tr("Мягкая, для ночи", "Soft, for the night")),
        (tr("Пузырьки", "Bubbles"), tr("Лопаются под пальцами", "They pop under your fingers")),
    ]
}

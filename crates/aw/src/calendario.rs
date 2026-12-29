//! Fechas del calendario de emisiones, en la hora local: semanas de lunes a domingo, nombre
//! del día y hora.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ZonedDateTime};
use std::borrow::Cow;

/// Día de la semana (0 = lunes).
fn dia(n: usize) -> Cow<'static, str> {
    match n {
        0 => t!("lunes"),
        1 => t!("martes"),
        2 => t!("miércoles"),
        3 => t!("jueves"),
        4 => t!("viernes"),
        5 => t!("sábado"),
        _ => t!("domingo"),
    }
}

/// Nombre del mes (1 = enero).
fn mes_largo(n: usize) -> Cow<'static, str> {
    match n {
        1 => t!("enero"),
        2 => t!("febrero"),
        3 => t!("marzo"),
        4 => t!("abril"),
        5 => t!("mayo"),
        6 => t!("junio"),
        7 => t!("julio"),
        8 => t!("agosto"),
        9 => t!("septiembre"),
        10 => t!("octubre"),
        11 => t!("noviembre"),
        _ => t!("diciembre"),
    }
}

/// Zona horaria con la que se dibuja el calendario.
pub struct Reloj {
    tz: TimeZone,
}

impl Default for Reloj {
    fn default() -> Self {
        Self {
            tz: TimeZone::system(),
        }
    }
}

/// Una semana, de lunes 00:00 a lunes 00:00 (marcas Unix).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Semana {
    pub desde: i64,
    pub hasta: i64,
}

impl Reloj {
    #[cfg(test)]
    pub fn con_zona(nombre: &str) -> Self {
        Self {
            tz: TimeZone::get(nombre).unwrap(),
        }
    }

    fn local(&self, ts: i64) -> ZonedDateTime {
        Timestamp::from_second(ts)
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .to_zoned_datetime(self.tz.clone())
    }

    fn fecha(&self, ts: i64) -> Date {
        self.local(ts).date()
    }

    fn medianoche(&self, d: Date) -> i64 {
        d.to_zoned_datetime(self.tz.clone())
            .map_or(0, |z| z.timestamp().as_second())
    }

    /// La semana de `ahora` movida `semanas` semanas (0 = esta, -1 = la anterior…).
    pub fn semana(&self, ahora: i64, semanas: i32) -> Semana {
        let hoy = self.fecha(ahora);
        let atras = i64::from(hoy.weekday().to_monday_zero_offset()) - 7 * i64::from(semanas);
        let lunes = hoy.checked_sub(Span::new().days(atras)).unwrap_or(hoy);
        let siguiente = lunes.checked_add(Span::new().days(7)).unwrap_or(lunes);
        Semana {
            desde: self.medianoche(lunes),
            hasta: self.medianoche(siguiente),
        }
    }

    /// Día (para agrupar): días desde 1970 en la hora local.
    pub fn dia(&self, ts: i64) -> i64 {
        let d = self.fecha(ts);
        // Cualquier número que crezca de uno en uno sirve.
        d.since(Date::constant(1970, 1, 1))
            .map_or(0, |s| i64::from(s.get_days()))
    }

    /// «hoy · miércoles 3», «mañana · jueves 4», «viernes 5».
    pub fn nombre_dia(&self, ts: i64, ahora: i64) -> String {
        let d = self.fecha(ts);
        let nombre = format!(
            "{} {}",
            dia(d.weekday().to_monday_zero_offset() as usize),
            d.day()
        );
        match self.dia(ts) - self.dia(ahora) {
            0 => t!("hoy · %{nombre}", nombre = nombre).to_string(),
            1 => t!("mañana · %{nombre}", nombre = nombre).to_string(),
            -1 => t!("ayer · %{nombre}", nombre = nombre).to_string(),
            _ => nombre,
        }
    }

    /// Lo mismo con poco sitio: «hoy», «mañana», «vie 5».
    pub fn dia_corto(&self, ts: i64, ahora: i64) -> String {
        match self.dia(ts) - self.dia(ahora) {
            0 => t!("hoy").into(),
            1 => t!("mañana").into(),
            -1 => t!("ayer").into(),
            _ => {
                let d = self.fecha(ts);
                let nombre = dia(d.weekday().to_monday_zero_offset() as usize);
                let nombre: String = nombre.chars().take(3).collect();
                format!("{nombre} {}", d.day())
            }
        }
    }

    /// «17:30».
    pub fn hora(&self, ts: i64) -> String {
        let z = self.local(ts);
        format!("{:02}:{:02}", z.hour(), z.minute())
    }

    /// «del 1 al 7 de diciembre», «del 29 de diciembre al 4 de enero».
    pub fn texto_semana(&self, s: Semana) -> String {
        let (a, b) = (self.fecha(s.desde), self.fecha(s.hasta - 1));
        let mes = |d: Date| mes_largo(d.month() as usize);
        if a.month() == b.month() {
            t!(
                "del %{day} al %{day2} de %{valor}",
                day = a.day(),
                day2 = b.day(),
                valor = mes(b)
            )
            .to_string()
        } else {
            t!(
                "del %{day} de %{valor} al %{day2} de %{valor2}",
                day = a.day(),
                valor = mes(a),
                day2 = b.day(),
                valor2 = mes(b)
            )
            .to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Miércoles 2026-12-02 18:00 en Madrid (17:00 UTC).
    const AHORA: i64 = 1_796_230_800;

    #[test]
    fn semanas_de_lunes_a_lunes() {
        let r = Reloj::con_zona("Europe/Madrid");
        let s = r.semana(AHORA, 0);
        // Lunes 30 de noviembre 00:00 en Madrid = 23:00 UTC del domingo.
        assert_eq!(s.desde, 1_796_166_000 - 86400 * 2);
        assert_eq!(s.hasta - s.desde, 7 * 86400);
        assert_eq!(r.texto_semana(s), "del 30 de noviembre al 6 de diciembre");
        let siguiente = r.semana(AHORA, 1);
        assert_eq!(siguiente.desde, s.hasta);
        assert_eq!(r.texto_semana(siguiente), "del 7 al 13 de diciembre");
    }

    #[test]
    fn nombres_de_dias_y_horas() {
        let r = Reloj::con_zona("Europe/Madrid");
        assert_eq!(r.nombre_dia(AHORA, AHORA), "hoy · miércoles 2");
        assert_eq!(r.nombre_dia(AHORA + 86400, AHORA), "mañana · jueves 3");
        assert_eq!(r.nombre_dia(AHORA - 86400, AHORA), "ayer · martes 1");
        assert_eq!(r.nombre_dia(AHORA + 3 * 86400, AHORA), "sábado 5");
        assert_eq!(r.dia_corto(AHORA, AHORA), "hoy");
        assert_eq!(r.dia_corto(AHORA + 86400, AHORA), "mañana");
        assert_eq!(r.dia_corto(AHORA + 3 * 86400, AHORA), "sáb 5");
        assert_eq!(r.hora(AHORA), "18:00");
        // Las 23:30 de Madrid ya son otro día en UTC, pero no aquí.
        assert_eq!(r.dia(AHORA + 5 * 3600 + 1800), r.dia(AHORA));
    }
}

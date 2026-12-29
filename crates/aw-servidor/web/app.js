// La web de aw. Habla con la API del servidor con la cookie de este navegador; nada de lo que
// llega de fuera (títulos, nombres) se mete como HTML: siempre textContent.

const $ = (id) => document.getElementById(id);

class NoAutorizado extends Error {}

async function api(metodo, ruta, cuerpo) {
  const opciones = { method: metodo, headers: {} };
  if (cuerpo !== undefined) {
    opciones.headers["Content-Type"] = "application/json";
    opciones.body = JSON.stringify(cuerpo);
  }
  const r = await fetch(ruta, opciones);
  if (r.status === 401) throw new NoAutorizado();
  if (!r.ok) {
    const e = new Error((await r.text()) || `${r.status} ${r.statusText}`);
    e.estado = r.status;
    throw e;
  }
  return r.status === 204 ? null : r.json();
}

function avisar(texto) {
  const p = $("aviso");
  p.textContent = texto;
  p.hidden = !texto;
}

function elemento(etiqueta, props = {}, ...hijos) {
  const e = document.createElement(etiqueta);
  for (const [k, v] of Object.entries(props)) {
    if (k === "class") e.className = v;
    else if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else e[k] = v;
  }
  e.append(...hijos.filter((h) => h !== null && h !== undefined));
  return e;
}

// «1 episodio», «3 episodios».
const cuantos = (n, uno, varios) => `${n} ${n === 1 ? uno : varios}`;

// Envuelve un manejador: errores al aviso, y sin sesión a la pantalla de entrar.
function accion(f) {
  return async (...args) => {
    try {
      avisar("");
      await f(...args);
    } catch (e) {
      if (e instanceof NoAutorizado) mostrarEntrar();
      else avisar(e.message);
    }
  };
}

// --- Pestañas -------------------------------------------------------------------------

const PESTANAS = ["viendo", "dispositivos", "anilist"];
let actual = "viendo";

function mostrarEntrar() {
  $("menu").hidden = true;
  for (const p of PESTANAS) $(p).hidden = true;
  $("entrar").hidden = false;
}

const cargar = {
  viendo: cargarViendo,
  dispositivos: cargarDispositivos,
  anilist: cargarAnilist,
};

const ir = accion(async (pestana) => {
  actual = pestana;
  $("entrar").hidden = true;
  $("menu").hidden = false;
  for (const p of PESTANAS) $(p).hidden = p !== pestana;
  for (const b of document.querySelectorAll("[data-pestana]")) {
    if (b.dataset.pestana === pestana) b.setAttribute("aria-current", "page");
    else b.removeAttribute("aria-current");
  }
  await cargar[pestana]();
});

// --- Viendo ---------------------------------------------------------------------------

function enlace(mediaId, ep) {
  return `aw://ver/${Number(mediaId)}/${Number(ep)}`;
}

function filaAnime(a) {
  const total = a.episodios ?? "?";
  const progreso = elemento("span", { class: "progreso", textContent: `${a.progreso} / ${total}` });
  const cambiar = (delta) =>
    accion(async () => {
      const [desde, progreso] = [a.progreso, a.progreso + delta];
      const nuevo = await api("POST", "/api/web/progreso", { media_id: a.media_id, progreso, desde });
      // Visto en otro sitio con esta página abierta: no se ha cambiado nada.
      if (![desde, progreso].includes(nuevo.progreso)) {
        avisar(`«${a.titulo}» había cambiado en otro sitio: vas por el ${nuevo.progreso}.`);
      }
      a.progreso = nuevo.progreso;
      a.estado = nuevo.estado;
      // Terminado y sin nota: ponérsela ahí mismo.
      const terminado = a.estado === "COMPLETED" && !a.puntuacion;
      fila.replaceWith(terminado ? filaNota(a) : filaAnime(a));
    });

  const siguiente = a.progreso + 1;
  const hay = a.descargados.includes(siguiente);
  const ver = hay
    ? elemento("a", { class: "ver", href: enlace(a.media_id, siguiente), textContent: `▶ ${siguiente}` })
    : elemento("span", { class: "ver no", textContent: faltaTexto(a, siguiente) });

  // El resto de lo descargado, por si quieres otro episodio.
  const otros = a.descargados.filter((e) => e !== siguiente);
  const lista = otros.length
    ? elemento(
        "details",
        {},
        elemento("summary", {
          textContent: cuantos(otros.length, "episodio más descargado", "episodios más descargados"),
        }),
        elemento(
          "div",
          { class: "episodios" },
          ...otros.map((e) => elemento("a", { href: enlace(a.media_id, e), textContent: e })),
        ),
      )
    : null;

  const fila = elemento(
    "li",
    {},
    elemento(
      "div",
      { class: "cabecera" },
      elemento("span", { class: "nombre", textContent: a.titulo }),
      a.estado === "REPEATING" ? elemento("span", { class: "etiqueta", textContent: "reviendo" }) : null,
      textoNota(a) ? elemento("span", { class: "nota", textContent: textoNota(a) }) : null,
    ),
    elemento(
      "div",
      { class: "controles" },
      elemento("button", { type: "button", textContent: "−", title: "Un episodio menos", onclick: cambiar(-1) }),
      progreso,
      elemento("button", { type: "button", textContent: "+", title: "Un episodio más", onclick: cambiar(1) }),
      ver,
    ),
    lista,
  );
  return fila;
}

function textoNota(a) {
  return a.puntuacion ? `nota ${a.puntuacion / 10}` : null;
}

// Fila de un anime recién terminado: pedir la nota.
function filaNota(a) {
  const campo = elemento("input", {
    type: "number", min: "0", max: "10", step: "any", required: true,
    placeholder: "0–10", ariaLabel: "Nota de 0 a 10", class: "campo-nota",
  });
  const fila = elemento(
    "li",
    {},
    elemento(
      "div",
      { class: "cabecera" },
      elemento("span", { class: "nombre", textContent: a.titulo }),
      elemento("span", { class: "etiqueta", textContent: "completado" }),
    ),
    elemento(
      "form",
      {
        class: "controles",
        onsubmit: accion(async (ev) => {
          ev.preventDefault();
          const e = await api("POST", "/api/web/nota", { media_id: a.media_id, nota: Number(campo.value) });
          fila.replaceWith(
            elemento("li", { class: "nota", textContent: `${a.titulo}: completado, ${textoNota(e)}.` }),
          );
        }),
      },
      campo,
      elemento("button", { textContent: "Guardar" }),
      elemento("button", {
        type: "button",
        class: "secundario",
        textContent: "Sin nota",
        onclick: () => fila.replaceWith(elemento("li", { class: "nota", textContent: `${a.titulo}: completado.` })),
      }),
    ),
  );
  setTimeout(() => campo.focus());
  return fila;
}

function faltaTexto(a, siguiente) {
  if (a.episodios && siguiente > a.episodios) return "terminado";
  if (a.emitido !== null && a.emitido !== undefined && siguiente > a.emitido) return `el ${siguiente} no ha salido`;
  return `el ${siguiente} no está descargado`;
}

async function cargarViendo() {
  const lista = $("lista");
  try {
    const animes = await api("GET", "/api/web/viendo");
    $("sin-sesion").hidden = true;
    lista.replaceChildren(...animes.map(filaAnime));
    if (!animes.length) lista.replaceChildren(elemento("li", { textContent: "No estás viendo nada." }));
  } catch (e) {
    if (e.estado === 409) {
      $("sin-sesion").hidden = false;
      lista.replaceChildren();
    } else throw e;
  }
}

// --- Dispositivos ---------------------------------------------------------------------

function fecha(segundos) {
  if (!segundos) return "nunca";
  return new Date(segundos * 1000).toLocaleString("es", { dateStyle: "medium", timeStyle: "short" });
}

async function cargarDispositivos() {
  const lista = await api("GET", "/api/dispositivos");
  $("lista-dispositivos").replaceChildren(
    ...lista.map((d) =>
      elemento(
        "li",
        {},
        elemento(
          "div",
          { class: "cabecera" },
          elemento("span", { class: "nombre", textContent: d.nombre }),
          d.actual ? elemento("span", { class: "etiqueta", textContent: "este" }) : null,
        ),
        elemento(
          "div",
          { class: "controles" },
          elemento("span", { class: "nota", textContent: `vinculado ${fecha(d.creado)} · último uso ${fecha(d.usado)}` }),
          elemento("button", {
            type: "button",
            textContent: "Quitar",
            onclick: accion(async () => {
              if (!confirm(`¿Quitar «${d.nombre}»? Tendrá que vincularse otra vez.`)) return;
              await api("DELETE", `/api/dispositivos/${Number(d.id)}`);
              if (d.actual) return mostrarEntrar();
              await cargarDispositivos();
            }),
          }),
        ),
      ),
    ),
  );
}

let temporizadorCodigo;

const nuevoCodigo = accion(async () => {
  const c = await api("POST", "/api/dispositivos/codigo");
  const p = $("codigo");
  const fin = Date.now() + c.caduca_en * 1000;
  clearInterval(temporizadorCodigo);
  const pintar = () => {
    const quedan = Math.max(0, Math.round((fin - Date.now()) / 1000));
    if (!quedan) {
      clearInterval(temporizadorCodigo);
      p.hidden = true;
      return;
    }
    const m = Math.floor(quedan / 60);
    const s = String(quedan % 60).padStart(2, "0");
    p.replaceChildren(
      "Código: ",
      elemento("strong", { textContent: c.codigo }),
      ` (vale una vez, ${m}:${s})`,
    );
  };
  pintar();
  p.hidden = false;
  temporizadorCodigo = setInterval(pintar, 1000);
});

// --- AniList --------------------------------------------------------------------------

async function cargarAnilist() {
  const inicio = await api("GET", "/api/web/inicio");
  const s = inicio.anilist;
  $("anilist-con").hidden = !s;
  $("anilist-sin").hidden = !!s;
  $("anilist-autorizar").href = inicio.url_autorizacion;
  if (s) {
    let texto = `El servidor usa la sesión de ${s.usuario}.`;
    if (s.pendientes) texto += ` ${cuantos(s.pendientes, "episodio", "episodios")} por anotar.`;
    if (s.error) texto += ` Último error: ${s.error}`;
    $("anilist-estado").textContent = texto;
  }
}

// --- Arranque -------------------------------------------------------------------------

document.addEventListener("DOMContentLoaded", () => {
  for (const b of document.querySelectorAll("[data-pestana]")) {
    b.addEventListener("click", () => ir(b.dataset.pestana));
  }
  $("actualizar").addEventListener("click", () => ir("viendo"));
  $("nuevo-codigo").addEventListener("click", nuevoCodigo);

  $("salir").addEventListener(
    "click",
    accion(async () => {
      if (!confirm("¿Salir? Este navegador tendrá que vincularse otra vez.")) return;
      await api("POST", "/api/web/salir");
      mostrarEntrar();
    }),
  );

  $("form-entrar").addEventListener(
    "submit",
    accion(async (ev) => {
      ev.preventDefault();
      const campo = ev.target.elements.codigo;
      await api("POST", "/web/entrar", { codigo: campo.value });
      campo.value = "";
      await ir("viendo");
    }),
  );

  $("form-anilist").addEventListener(
    "submit",
    accion(async (ev) => {
      ev.preventDefault();
      const campo = ev.target.elements.token;
      await api("PUT", "/api/anilist", { token: campo.value });
      campo.value = "";
      await cargarAnilist();
    }),
  );

  $("anilist-quitar").addEventListener(
    "click",
    accion(async () => {
      if (!confirm("¿Quitar la sesión de AniList del servidor? Lo que quede por anotar se pierde.")) return;
      await api("DELETE", "/api/anilist");
      await cargarAnilist();
    }),
  );

  // Al volver del reproductor, el progreso puede haber cambiado.
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible" && actual === "viendo" && $("entrar").hidden) {
      ir("viendo");
    }
  });

  arrancar();
});

// `aw web` abre la página con `#codigo=…`: se quita de la barra de direcciones (y del
// historial) y, si este navegador aún no ha entrado, se usa para entrar.
const codigoUrl = new URLSearchParams(location.hash.slice(1)).get("codigo");
if (codigoUrl) history.replaceState(null, "", location.pathname + location.search);

const arrancar = accion(async () => {
  if (codigoUrl) {
    try {
      await api("GET", "/api/web/inicio");
    } catch (e) {
      if (!(e instanceof NoAutorizado)) throw e;
      try {
        await api("POST", "/web/entrar", { codigo: codigoUrl });
      } catch (e) {
        mostrarEntrar();
        throw e;
      }
    }
  }
  await ir("viendo");
});

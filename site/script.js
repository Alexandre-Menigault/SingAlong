// Choix de l'album : change la capture et la couleur d'accent de la page.
const shot = document.getElementById("shot");
const covers = document.querySelectorAll(".covers button");
for (const button of covers) {
  button.addEventListener("click", () => {
    const album = button.dataset.album;
    document.body.dataset.album = album;
    shot.src = `img/${album}.webp`;
    for (const other of covers) other.setAttribute("aria-pressed", String(other === button));
  });
}

// Démonstration du tap-sync : ↓ place un repère, ↑ l'enlève (comme dans l'application).
const lines = document.querySelectorAll("#lines li");
const status = document.getElementById("status");
const tap = document.getElementById("tap");
const undo = document.getElementById("undo");
let marked = 0;

function show(next) {
  marked = Math.max(0, Math.min(lines.length, next));
  lines.forEach((line, i) => line.classList.toggle("current", i === marked - 1));
  status.textContent = marked === 0 ? "Try it: no line marked yet."
    : marked === lines.length ? "Every line has a marker: ready to save."
    : `${marked} of ${lines.length} lines marked.`;
}

tap.addEventListener("click", () => show(marked + 1));
undo.addEventListener("click", () => show(marked - 1));
// Les flèches ne sont captées que sur la démonstration, pour ne pas bloquer le défilement.
document.querySelector(".tap").addEventListener("keydown", (event) => {
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  event.preventDefault();
  show(marked + (event.key === "ArrowDown" ? 1 : -1));
});

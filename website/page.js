const still = window.matchMedia("(prefers-reduced-motion: reduce)");

// Recordings play while they are on screen, unless someone stopped them or prefers less motion.
const watch = new IntersectionObserver((entries) => {
  for (const { target, isIntersecting } of entries) {
    if (!isIntersecting) target.pause();
    else if (!still.matches && !("stopped" in target.dataset)) target.play().catch(() => {});
  }
}, { threshold: 0.3 });

for (const video of document.querySelectorAll("video")) {
  watch.observe(video);
  video.addEventListener("click", () => toggle(video));
}

function toggle(video) {
  if (video.paused) {
    delete video.dataset.stopped;
    video.play().catch(() => {});
  } else {
    video.dataset.stopped = "";
    video.pause();
  }
}

const session = document.querySelector("#session video");
const pause = document.querySelector("#session .pause");
const chapters = [...document.querySelectorAll(".chapters button")];

pause.addEventListener("click", () => toggle(session));
session.addEventListener("play", () => (pause.textContent = "Pause"));
session.addEventListener("pause", () => (pause.textContent = "Play"));

for (const chapter of chapters) {
  chapter.addEventListener("click", () => {
    session.currentTime = Number(chapter.dataset.at);
    if (still.matches) return;
    delete session.dataset.stopped;
    session.play().catch(() => {});
  });
}

function follow() {
  const now = chapters.findLast((chapter) => session.currentTime >= Number(chapter.dataset.at) - 0.05);
  for (const chapter of chapters) {
    if (chapter === now) chapter.setAttribute("aria-current", "step");
    else chapter.removeAttribute("aria-current");
  }
}
session.addEventListener("timeupdate", follow);
session.addEventListener("seeked", follow);
follow();

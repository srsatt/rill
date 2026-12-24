try {
  const dark = localStorage.getItem("rill-theme") === "dark";
  document.documentElement.classList.toggle("dark", dark);
  document.documentElement.style.colorScheme = dark ? "dark" : "light";
} catch {
  document.documentElement.style.colorScheme = "light";
}

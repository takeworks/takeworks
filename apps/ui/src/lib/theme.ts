// Light, dark, or follow the system. index.html sets the background before drawing; here we only handle changes.
export type Theme = "system" | "light" | "dark"
const mentions = matchMedia("(prefers-color-scheme:dark)")
export const currentTheme = (): Theme => (localStorage.skTheme as Theme | undefined) ?? "system"
const apply = () => { const n = currentTheme(); document.documentElement.classList.toggle("dark", n === "system" ? mentions.matches : n === "dark") }
export const setTheme = (n: Theme) => { if (n === "system") delete localStorage.skTheme; else localStorage.skTheme = n; apply() }
mentions.addEventListener("change", apply)

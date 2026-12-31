# TakeWorks interface

React 19, TypeScript, Vite and Knowns UI.

```sh
bun install
bun run dev      # uses data from the app running on port 4870
bun run build    # checks types, then writes dist/
npx knowns-ui@latest add <name>   # adds a Knowns UI component
```

- `src/lib`: data, motion, playback clock
- `src/screens`: whole screens
- `src/parts`: pieces of a screen
- `src/styles`: CSS
- Anything that changes every frame goes through `lib/playback-clock.ts`, not React state.
- Do not reorder or rewrap the `iframe` elements: the browser would reload the pictures.

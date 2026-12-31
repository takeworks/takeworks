import * as T from "three"
import * as garden from "./garden"
import { createScenes } from "./scenes"
;(window as any).Cutaway = { ...garden, createScenes, T }

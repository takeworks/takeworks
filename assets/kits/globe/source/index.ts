import * as globe from "./globe"
import { createSatellite } from "./satellite"
;(window as any).Globe = { ...globe, createSatellite }

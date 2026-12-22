import type { Atmosphere, City, Current, Phase, Weather } from "./bridge";
import type { Key } from "./i18n";

export function conditions(p: Atmosphere, forecast?: Current) {
  if (!p.live || !p.city || !forecast) return { weather:p.weather, phase:p.phase };
  const code = forecast.weather_code;
  const weather: Weather = code <= 1 ? "clear" : code <= 48 ? "cloudy" :
    (code >= 71 && code <= 77) || code === 85 || code === 86 ? "snow" : "rain";
  let hour: number;
  try {
    hour = Number(new Intl.DateTimeFormat("en-GB", {
      hour:"2-digit", hourCycle:"h23", timeZone:p.city.timezone
    }).format(new Date()));
  } catch {
    // A newer IANA zone may not yet be available in the installed WebView.
    hour = forecast.is_day ? 12 : 0;
  }
  const phase: Phase = forecast.is_day ? hour < 8 ? "dawn" : hour >= 18 ? "dusk" : "day"
    : hour >= 5 && hour < 7 ? "dawn" : hour >= 17 && hour < 20 ? "dusk" : "night";
  return {weather, phase};
}

export const weatherKey = (weather: Weather) =>
  weather === "theme" ? "themeWeather" : weather === "clear" ? "clearWeather" : weather;

export function cityName(c:City) {
  const country = /^[A-Z]{2}$/.test(c.country)
    ? new Intl.DisplayNames(document.documentElement.lang, {type:"region"}).of(c.country) : c.country;
  return [c.name,c.admin1,country].filter(Boolean).join(", ");
}

export function manualControls(p:Atmosphere, tr:(k:Key)=>string) {
  const weather:Weather[] = ["theme","clear","rain","snow","cloudy"];
  const phases:Phase[] = ["dawn","day","dusk","night"];
  return `<div class="manual-sky">
    <label>${tr("weather")}<select data-weather>
      ${weather.map(w=>`<option value="${w}" ${p.weather===w?"selected":""}>${tr(weatherKey(w))}</option>`).join("")}
    </select></label>
    <label>${tr("daytime")}<select data-phase>
      ${phases.map(v=>`<option value="${v}" ${p.phase===v?"selected":""}>${tr(v)}</option>`).join("")}
    </select></label>
  </div>`;
}

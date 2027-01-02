"use client";
import { useReportWebVitals } from "next/web-vitals";

export function Vitals() {
  useReportWebVitals((metric) => performance.mark(`vital:${metric.name}:${Math.round(metric.value)}`));
  return null;
}

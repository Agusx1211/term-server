import { Activity, CircleCheck, CirclePause, CircleX, Hand } from "lucide-preact";
import type { ProgramStatus } from "../../shared/types";
import { programDescription, programLabels, programTitle } from "../lib/program-status";

export function ProgramActivity({ record, pane = false }: { record: ProgramStatus; pane?: boolean }) {
  const Icon = record.state === "blocked" ? Hand : record.state === "error" ? CircleX
    : record.state === "done" ? CircleCheck : record.state === "idle" ? CirclePause : Activity;
  const label = record.progress == null ? programLabels[record.state]
    : `${record.state === "blocked" ? "Wait · " : ""}${record.progress}%`;
  const detail = `${programDescription(record)} · ${label}`;
  return (
    <span
      class={`${pane ? "pane-activity" : "activity-status-badge"} program-activity ${record.state}`}
      title={detail}
      aria-label={detail}
    >
      {pane && <span class="pane-activity-kind">{programTitle(record)}</span>}
      <span class="pane-activity-state"><Icon size={11} /> {label}</span>
      {record.progress != null && (
        <span class="program-progress" style={{ width: `${record.progress}%` }} />
      )}
    </span>
  );
}

export function ProgramReports({ programs }: { programs: ProgramStatus[] }) {
  return (
    <section class="process-section program-reports" aria-label="Program reports">
      <div class="process-section-heading"><span>Program reports</span><span>{programs.length}</span></div>
      {programs.slice().reverse().map((record) => {
        const title = programTitle(record);
        const origin = [record.app, record.id].filter((value) => value && value !== title).join(" / ");
        return (
          <div class="program-report" key={record.id}>
            <ProgramActivity record={record} />
            <div>
              <strong>{title}</strong>
              {origin && <code>{origin}</code>}
              {record.message && <p>{record.message}</p>}
              <small>{record.kind && `${record.kind} · `}{new Date(record.updatedAt).toLocaleString()}</small>
            </div>
          </div>
        );
      })}
    </section>
  );
}

// The parse model of a gantt diagram, read from v12's `ganttDb`.
const time = (d) => (d instanceof Date ? (Number.isNaN(d.getTime()) ? 'invalid' : d.getTime()) : (d ?? null));

// `config` is v12's config after the render (`{}` without one): the front matter's
// `displayMode` ends up there, so the model reports the mode the chart is drawn in.
export function model(db, config) {
  const tasks = db.getTasks().map((t) => ({
    id: t.id,
    section: t.section,
    task: t.task,
    startTime: time(t.startTime),
    endTime: time(t.endTime),
    renderEndTime: time(t.renderEndTime),
    manualEndTime: !!t.manualEndTime,
    processed: !!t.processed,
    classes: t.classes,
    active: !!t.active,
    done: !!t.done,
    crit: !!t.crit,
    milestone: !!t.milestone,
    vert: !!t.vert,
    order: t.order,
  }));
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    dateFormat: db.getDateFormat(),
    axisFormat: db.getAxisFormat(),
    tickInterval: db.getTickInterval() ?? null,
    todayMarker: db.getTodayMarker(),
    includes: db.getIncludes(),
    excludes: db.getExcludes(),
    inclusiveEndDates: db.endDatesAreInclusive(),
    topAxis: db.topAxisEnabled(),
    weekday: db.getWeekday(),
    displayMode: db.getDisplayMode() || config.gantt?.displayMode || '',
    sections: db.getSections(),
    links: Object.fromEntries(db.getLinks()),
    tasks,
  };
}

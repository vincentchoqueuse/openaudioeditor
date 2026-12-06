// stages.js — the tabs of the panel on the right, the sound going down: Source (where it comes from: the file and its
// crop, or the formula that makes it), Effects (the stack on it, each on or off), View (the representations under the
// waveform), and Markers (marks at a time or over a band of frequencies, drawn on the views). The middle stays; the panel follows.
export const STAGES = [
  { id: 'source', label: 'Source', icon: 'open', sub: 'Where the sound comes from: the file and its crop, or its code', key: 'o' },
  { id: 'process', label: 'Effects', icon: 'stack', sub: 'Effects on the sound, each on or off', key: 'p' },
  { id: 'view', label: 'View', icon: 'analyse', sub: 'Representations under the waveform', key: 'v' },
  { id: 'markers', label: 'Markers', icon: 'marker', sub: 'Marks at a time or over a band, named and coloured', key: 'k' },
];

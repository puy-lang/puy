// The units of `uses` are sorted by name, ignoring case, within the groups between blank lines.
// Comments go with their units; one between a unit and its `;` goes before the unit.
program UsesSorted;

uses // the units
  system.Classes,
  // the tasks
  Puy.Tasks in 'tasks.pas', // trailing the tasks
  Zeta { kept by Zeta }, Alpha,
  Puy.Net,

  Shapes,
  Puy.Net.Http
  // the component
  ;

begin
end.

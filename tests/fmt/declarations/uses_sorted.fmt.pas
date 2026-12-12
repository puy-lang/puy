// The units of `uses` are sorted by name, ignoring case, within the groups between blank lines.
// Comments go with their units; one between a unit and its `;` goes before the unit.
program UsesSorted;

uses // the units
  Alpha,
  Puy.Net,
  // the tasks
  Puy.Tasks in 'tasks.pas', // trailing the tasks
  system.Classes,
  Zeta { kept by Zeta } ,

  // the component
  Puy.Net.Http,
  Shapes;

begin
end.

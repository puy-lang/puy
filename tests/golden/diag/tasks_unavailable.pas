program TasksUnavailable;

// TTask.Run of Delphi's System.Threading and TThread of System.Classes are E3022 with what to use
// instead (docs/spec/stdlib/Puy.Tasks/README.md 6, System.Classes/README.md 3); TThread is found
// without `uses System.Classes`.
uses Puy.Tasks;

var
  T: TThread;

begin
  TTask.Run(procedure begin end);
end.

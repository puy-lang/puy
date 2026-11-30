// A file operation made while another task can run is done on a runtime thread (docs/spec/tasks.md
// 3). Whether the other task runs first is not promised: a call the thread finished by its first
// poll is not a wait. So the other task's result is printed after its end, not by the task. The
// runner's file system completes at once, so this is a case of the CLI.
program TasksFileWait;

uses
  System.IOUtils, Puy.Tasks;

begin
  var F := TTask.Future<string>(
    function: string
    begin
      Result := 'the other task ran';
    end);
  TFile.WriteAllText('out.txt', 'data');
  WriteLn('written: ', TFile.ReadAllText('out.txt'));
  WriteLn(F.Value);
  // Alone again: done at once, and in order
  TFile.WriteAllText('out.txt', 'more');
  WriteLn('alone: ', TFile.ReadAllText('out.txt'));
end.

// One `ReadLn` statement holds standard input: the words of its line are not taken by another
// task reading at the same time, though the first read waits for the host
// (docs/spec/tasks.md 11.1).
program TasksStdinReadLn;

uses
  Puy.Tasks;

function Reader(const Name: string): ITask;
begin
  Result := TTask.Future(
    procedure
    var
      A, B: Integer;
    begin
      ReadLn(A, B);
      WriteLn(Name, ': ', A, ' ', B);
    end);
end;

begin
  var T1 := Reader('first');
  var T2 := Reader('second');
  T1.Wait;
  T2.Wait;
end.

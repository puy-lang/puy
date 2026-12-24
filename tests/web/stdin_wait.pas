program StdinWait;

// While a task waits for a line of the pipe of standard input, the other tasks run
// (docs/spec/web.md 4.2): the pipe empty and open is a wait, not the end. Once the page closes
// the pipe, the program reads the end (`Eof` true, `ReadLn` gives ''). The driver of
// web/run.mjs writes only after the other task has run.

uses System.SysUtils, Puy.Tasks;

begin
  var Other := TTask.Future(
    procedure
    begin
      Sleep(20);
      WriteLn('the other task ran while ReadLn waited');
    end);
  var S: string;
  ReadLn(S);
  WriteLn('read: ', S);
  Other.Wait;
  WriteLn('waiting again');
  ReadLn(S);
  WriteLn('after the close: [', S, '] Eof=', Eof);
end.

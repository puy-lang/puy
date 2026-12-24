program Notify;

// The clock and the standard input moved from the page (docs/guide/web.md): one task sleeps
// 1 s and then notifies, while the main one waits for lines of standard input. The page
// notify.html starts the program with a clock that only its buttons move and with a pipe its
// input field writes to, so the notification comes when the page moves the clock by 1 s and
// not after 1 s of real time, and the page keeps working while ReadLn waits.
//
// The same program runs with the input fixed before it starts, as in the template page of
// `puy build --target web` or natively
// (`printf 'Alice\nfirst\nsecond' | puy run notify.pas`); the notification then comes after
// 1 s of real time.

uses
  Puy.Tasks,
  System.SysUtils;

begin
  var Reminder := TTask.Future(
    procedure
    begin
      Sleep(1000);
      WriteLn('reminder: 1 second passed');
    end
  );
  var Name: string;
  Write('name? ');
  ReadLn(Name); // waits for the page; the reminder still fires
  WriteLn('hello, ', Name);
  // Eof waits while the input is empty and open, and is true once it is closed and read
  while not Eof do
  begin
    var Line: string;
    ReadLn(Line);
    WriteLn('line: ', Line);
  end;
  WriteLn('end of input');
  Reminder.Wait;
end.

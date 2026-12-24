program StdinLimit;

// The pipe of standard input holds at most its limit of unread bytes (here `limit: 4`;
// docs/spec/web.md 4.2): a write past it waits until the program reads, then resolves once the
// pipe has taken all of it. Writes go in in the order they were called, whether through
// `write` or the stream `writable`.

uses System.SysUtils;

begin
  WriteLn('ready');
  Sleep(1000);
  var S: string;
  while not Eof do
  begin
    ReadLn(S);
    WriteLn('read: ', S);
  end;
end.

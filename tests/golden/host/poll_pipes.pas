// puy-test: test-pipes, clock=0
program PollPipes;

// A TPoll waits for a named pipe listener of the runner and its connection. Anonymous pipes
// are native, and Windows pipes keep the readiness of their last events (see
// tests/cli/poll_loopback), so they are not in this case.
uses
  System.SysUtils, Puy.IO, Puy.IO.Poll, Puy.IO.Pipes, Puy.Tasks;

procedure Show(const Title: string; const Ready: TArray<TPollReady>);
begin
  var Line := Title + ':';
  for var R in Ready do
  begin
    Line := Line + ' ' + IntToStr(R.Tag);
    if TPollEvent.Read in R.Events then
      Line := Line + 'r';
    if TPollEvent.Write in R.Events then
      Line := Line + 'w';
  end;
  WriteLn(Line);
end;

begin
  var Poll := TPoll.Create;
  var Listener := TNamedPipeListener.Listen('poll');
  Poll.Add(Listener, [TPollEvent.Read], 3);
  Show('listening', Poll.Wait(0));
  var Client := TNamedPipe.Connect('poll');
  Show('client', Poll.Wait);
  var Server := Listener.Accept;
  Poll.Add(Server, [TPollEvent.Read], 4);
  Show('accepted', Poll.Wait(0));
  Client.WriteText('x');
  Show('data', Poll.Wait);
end.

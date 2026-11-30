// puy-test: test-net, clock=0
program UnixLoopback;

// Each connection has its own task. A half-close ends the request while leaving the
// client able to read the reply, and closing the listener makes its path reusable.
uses
  System.SysUtils, System.Classes, Puy.Net.Sockets, Puy.Tasks;

function ReadAll(Stream: TUnixClient): string;
begin
  Result := '';
  var Buffer: TBytes;
  SetLength(Buffer, 3);
  var Count := Stream.Read(Buffer, Length(Buffer));
  while Count > 0 do
  begin
    Result := Result + TEncoding.UTF8.GetString(Buffer, 0, Count);
    Count := Stream.Read(Buffer, Length(Buffer));
  end;
end;

function Serve(Listener: TUnixListener): IFuture<string>;
begin
  Result := TTask.Future<string>(
    function: string
    begin
      var Connection := Listener.Accept(1000);
      Result := ReadAll(Connection);
      Connection.WriteText('echo: ' + Result);
      Connection.Close;
    end);
end;

begin
  var Listener := TUnixListener.Listen('./echo.sock');
  WriteLn('listening on ', Listener.Path);
  var FirstTask := Serve(Listener);
  var FirstClient := TUnixClient.Connect(Listener.Path, 1000);
  var SecondTask := Serve(Listener);
  var SecondClient := TUnixClient.Connect(Listener.Path, 1000);
  FirstClient.WriteText('first');
  SecondClient.WriteText('second');
  FirstClient.ShutdownWrite;
  SecondClient.ShutdownWrite;
  WriteLn('server got ', FirstTask.Value, ' and ', SecondTask.Value);
  WriteLn(ReadAll(FirstClient));
  WriteLn(ReadAll(SecondClient));
  Listener.Close;
  Listener.Close;
  var Again := TUnixListener.Listen('./echo.sock');
  WriteLn('listening again on ', Again.Path);
  Again.Close;
end.

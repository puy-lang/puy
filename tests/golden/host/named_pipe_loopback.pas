// puy-test: test-pipes, clock=0
program NamedPipeLoopback;

// A listener serves each connection in its own task. On Unix the name maps to a socket in the
// runtime directory, which a Unix domain socket client reaches too, and closing the listener
// makes the name free again.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.IO.Pipes, Puy.Net.Sockets, Puy.Tasks;

function ReadText(Stream: TIOStream; Count: Integer): string;
begin
  var Buffer: TBytes;
  SetLength(Buffer, Count);
  Stream.ReadBuffer(Buffer, Count);
  Result := TEncoding.UTF8.GetString(Buffer);
end;

procedure WriteText(Stream: TIOStream; const Text: string);
begin
  var Bytes := TEncoding.UTF8.GetBytes(Text);
  Stream.WriteBuffer(Bytes, Length(Bytes));
end;

function ReadRest(Stream: TIOStream): string;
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

begin
  var Listener := TNamedPipeListener.Listen('echo-1');
  WriteLn(Listener.Path);
  var Server := TTask.Future(
    procedure
    begin
      for var I := 1 to 2 do
      begin
        var Client := Listener.Accept;
        var Request := ReadText(Client, 4);
        WriteText(Client, 'echo ' + Request);
        Client.Close;
      end;
    end);

  var Pipe := TNamedPipe.Connect('echo-1');
  WriteLn(Pipe.CanSeek, ' ', Pipe.ReadTimeout, ' ', Pipe.WriteTimeout);
  WriteText(Pipe, 'ping');
  WriteLn(ReadRest(Pipe));
  Pipe.Close;

  var Socket := TUnixClient.Connect(Listener.Path, 1000);
  WriteText(Socket, 'unix');
  WriteLn(ReadRest(Socket));
  Server.Wait;

  Listener.Close;
  try
    TNamedPipe.Connect('echo-1', 1000);
  except
    on E: EInOutError do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  Listener := TNamedPipeListener.Listen('echo-1');
  WriteLn(Listener.Path);
end.

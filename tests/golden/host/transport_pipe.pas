// puy-test: test-pipes, clock=0
program TransportPipe;

// pipe:name is the named pipe on the native runtime: TTransport.Listen and TTransport.Dial reach
// each other through it, and TNamedPipeListener serves as IStreamListener.
uses
  System.SysUtils, System.Classes, Puy.IO, Puy.IO.Pipes, Puy.Net.Transport, Puy.Tasks;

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

begin
  var Listener := TTransport.Listen('pipe:transport-1');
  WriteLn(Listener.Address);
  var Server := TTask.Future<string>(
    function: string
    begin
      var Stream := Listener.AcceptStream;
      Result := ReadText(Stream, 4);
      WriteText(Stream, 'pong');
      Stream.Close;
    end
  );
  var Client := TTransport.Dial('pipe:transport-1', 1000);
  WriteText(Client, 'ping');
  WriteLn(ReadText(Client, 4), ' ', Server.Value, ' ', Client.ClassName);
  Client.Close;

  var Dialer: IStreamDialer := TNamedPipeDialer.Create('transport-1');
  WriteLn(Dialer.Address);
  Listener.Close;
  try
    Dialer.Dial(1000);
  except
    on E: EInOutError do WriteLn(E.ClassName, ' ', E.ErrorKind, ': ', E.Message);
  end;
  try
    TTransport.Dial('pipe:bad name');
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end.

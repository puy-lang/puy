// puy-test: native-only, tls, test-ext, test-net=native
// Close can run while the transport waits to finish writing ClientHello.
program TlsClientCloseDuringHandshake;

uses System.SysUtils, System.Classes, Puy.Net.Tls, Puy.Tasks, Puy.Isolates;

type
  TWaitingStream = class(TMemoryStream)
  public
    Started: TChannel<Integer>;
    ResumeWrite: TChannel<Integer>;
    function Write(const Buffer: TBytes; Offset, Count: Integer): Integer; overload; override;
  end;

function TWaitingStream.Write(const Buffer: TBytes; Offset, Count: Integer): Integer;
begin
  Started.Send(1);
  ResumeWrite.Receive;
  Result := Count;
end;

begin
  var Inner := TWaitingStream.Create;
  Inner.Started := TChannel<Integer>.Create;
  Inner.ResumeWrite := TChannel<Integer>.Create;
  var Options := Default(TTlsClientOptions);
  Options.ServerName := 'localhost';
  var Tls := TTlsStream.Create(Inner, Options, False);
  var Pending := TTask.Future(
    procedure
    begin
      var Buffer := TEncoding.UTF8.GetBytes('hello');
      try
        Tls.Write(Buffer, Length(Buffer));
      except
        on E: EStreamError do WriteLn(E.Message);
      end;
    end);
  Inner.Started.Receive;
  Tls.Close;
  Inner.ResumeWrite.Send(1);
  Pending.Wait;
end.

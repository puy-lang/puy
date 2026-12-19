program InterfaceResolutionUnit;

// A method resolution clause may name an interface declared in a unit of `uses` (objects.md 7.1):
// the interface is found as a type name is, so `IStreamListener.Close = Shut` applies.
uses
  System.SysUtils, Puy.IO;

type
  TListener = class(TRefObject, IStreamListener)
  public
    procedure IStreamListener.Close = Shut;
    procedure Shut;
    procedure Close;
    function AcceptStream(Timeout: Integer = -1): TIOStream;
    function Address: string;
  end;

procedure TListener.Shut;
begin
  WriteLn('Shut');
end;

procedure TListener.Close;
begin
  WriteLn('Close');
end;

function TListener.AcceptStream(Timeout: Integer): TIOStream;
begin
  Result := nil;
end;

function TListener.Address: string;
begin
  Result := 'test:';
end;

begin
  var Listener := TListener.Create;
  var AsInterface: IStreamListener := Listener;
  AsInterface.Close;
  Listener.Close;
  WriteLn(AsInterface.Address);
end.

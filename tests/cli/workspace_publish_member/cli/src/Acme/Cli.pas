unit Acme.Cli;

interface

function Message: string;

implementation

uses
  Acme.Core, Acme.Text;

function Message: string;
begin
  Result := Shout(Greeting);
end;

end.

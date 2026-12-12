unit Acme.Core;

interface

function Greeting: string;

implementation

function Greeting: string;
begin
  Result := 'hello from core';
end;

end.

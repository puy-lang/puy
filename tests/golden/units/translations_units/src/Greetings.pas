unit Greetings;

// Resourcestrings of a unit: their context is the unit's name and their own, compared ignoring
// case (Puy.Translations README 4).

interface

resourcestring
  SHello = 'Hello';

function Bye: string;

implementation

resourcestring
  SBye = 'Bye';

function Bye: string;
begin
  Result := SBye;
end;

end.

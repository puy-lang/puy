// Merges the extracted template into the translations: an unchanged entry keeps its
// translation, a changed text or name takes the old translation as fuzzy with the previous text,
// an obsolete entry with the same key comes back, and a translated entry no longer used becomes
// obsolete while an untranslated one is dropped.
program Shop;

uses System.SysUtils, Puy.Translations;

resourcestring
  SWelcome = 'Welcome!';
  SCart = 'Your cart is empty.';
  SCheckoutNow = 'Check out';
  SRestored = 'Restored';
  SNew = 'New text';

begin
  WriteLn(SWelcome, SCart, SCheckoutNow, SRestored, SNew);
  WriteLn(Format(TrN('%d item', '%d items in the cart', 3), [3]));
end.

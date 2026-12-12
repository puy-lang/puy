unit Puy.Translations;

// The translations of the program's strings: resourcestrings and TrN read the language of the
// running task (WithLanguage) or the isolate's default, from gettext PO catalogs.
// See docs/spec/stdlib/Puy.Translations/README.md.

interface

uses
  System.SysUtils;

{$I Puy.Translations/TTranslations.Interface.inc}

implementation

uses
  Puy.Translations.Native,
  System.Generics.Collections,
  System.IOUtils;

{$I Puy.Translations/TTranslations.Implementation.inc}

end.

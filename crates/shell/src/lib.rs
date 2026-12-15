//! Barra de tarefas do Windows: esconder e devolver com segurança.
//!
//! Nada de injetar código no Explorer: só mostramos/escondemos as janelas da barra
//! (`Shell_TrayWnd` e `Shell_SecondaryTrayWnd`) e ligamos o "ocultar automaticamente"
//! para a área útil da tela crescer. O estado original fica salvo em
//! `%APPDATA%\Vitral\barra.txt`, para o vigia (`vitral-guard.exe`) conseguir devolver a
//! barra exatamente como estava mesmo se o Vitral fechar de repente.

pub mod gamma;
pub mod handoff;
pub mod taskbar;
pub mod vdesk;

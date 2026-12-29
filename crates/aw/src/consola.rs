//! La ventana de consola en Windows: aw es un programa de terminal, así que Windows le crea
//! una si no se lanza desde una (doble clic, o el navegador con un enlace `aw://`).

/// ¿Tiene aw una consola solo para él (no se ha lanzado desde una terminal)? Solo en Windows.
pub fn propia() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::GetConsoleProcessList;
        let mut procesos = [0u32; 2];
        // SAFETY: el búfer es de 2 elementos y se le dice así.
        unsafe { GetConsoleProcessList(procesos.as_mut_ptr(), 2) == 1 }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Cierra la ventana de consola propia (la salida ya no se verá).
pub fn soltar() {
    #[cfg(windows)]
    // SAFETY: sin argumentos; si no hay consola, no hace nada.
    unsafe {
        windows_sys::Win32::System::Console::FreeConsole();
    }
}

/// Para que no se cierre la ventana sin poder leer lo que dice.
pub fn esperar_intro() {
    println!("{}", t!("\nPulsa Intro para cerrar."));
    let mut linea = String::new();
    let _ = std::io::stdin().read_line(&mut linea);
}

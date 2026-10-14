//! UI translations: English, Dutch, French, German, Spanish, Italian.
//! English strings are the lookup keys.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;

/// Column order of `TABLE`; also the order shown in Settings.
pub const LANGUAGES: [&str; 6] = ["English", "Nederlands", "Français", "Deutsch", "Español", "Italiano"];

static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// `choice`: 0 = follow Windows, 1..=6 = index into LANGUAGES + 1.
pub fn set_language(choice: u32) {
    let lang = if choice == 0 { system_language() } else { (choice as usize - 1).min(LANGUAGES.len() - 1) };
    CURRENT.store(lang, Ordering::Relaxed);
}

fn system_language() -> usize {
    // Primary language id = low 10 bits of the LANGID.
    match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        0x13 => 1,
        0x0c => 2,
        0x07 => 3,
        0x0a => 4,
        0x10 => 5,
        _ => 0,
    }
}

fn index() -> &'static HashMap<&'static str, usize> {
    static INDEX: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    INDEX.get_or_init(|| TABLE.iter().enumerate().map(|(i, row)| (row[0], i)).collect())
}

/// Translates an English UI string; unknown strings are returned unchanged.
pub fn t(en: &'static str) -> &'static str {
    let lang = CURRENT.load(Ordering::Relaxed);
    match index().get(en) {
        Some(&i) => TABLE[i][lang],
        None => en,
    }
}

/// Translates and fills `{0}`, `{1}`, ... placeholders.
pub fn tf(en: &'static str, args: &[&str]) -> String {
    let mut s = t(en).to_string();
    for (i, a) in args.iter().enumerate() {
        s = s.replace(&format!("{{{i}}}"), a);
    }
    s
}

#[rustfmt::skip]
static TABLE: &[[&str; 6]] = &[
    // en, nl, fr, de, es, it
    // --- pages ---
    ["Processes", "Processen", "Processus", "Prozesse", "Procesos", "Processi"],
    ["Performance", "Prestaties", "Performances", "Leistung", "Rendimiento", "Prestazioni"],
    ["Startup apps", "Opstart-apps", "Applications de démarrage", "Autostart-Apps", "Aplicaciones de arranque", "App di avvio"],
    ["Users", "Gebruikers", "Utilisateurs", "Benutzer", "Usuarios", "Utenti"],
    ["Details", "Details", "Détails", "Details", "Detalles", "Dettagli"],
    ["Services", "Services", "Services", "Dienste", "Servicios", "Servizi"],
    ["Network", "Netwerk", "Réseau", "Netzwerk", "Red", "Rete"],
    ["Settings", "Instellingen", "Paramètres", "Einstellungen", "Configuración", "Impostazioni"],
    ["Type a name, publisher, or PID to search", "Typ een naam, uitgever of PID om te zoeken", "Tapez un nom, un éditeur ou un PID pour rechercher", "Name, Herausgeber oder PID zum Suchen eingeben", "Escriba un nombre, un editor o un PID para buscar", "Digita un nome, un editore o un PID da cercare"],
    // --- toolbar & menus ---
    ["Run new task", "Nieuwe taak uitvoeren", "Exécuter une nouvelle tâche", "Neuen Task ausführen", "Ejecutar nueva tarea", "Esegui nuova attività"],
    ["End task", "Taak beëindigen", "Fin de tâche", "Task beenden", "Finalizar tarea", "Termina attività"],
    ["Efficiency mode", "Efficiëntiemodus", "Mode efficacité", "Effizienzmodus", "Modo de eficiencia", "Modalità efficienza"],
    ["Enable", "Inschakelen", "Activer", "Aktivieren", "Habilitar", "Abilita"],
    ["Disable", "Uitschakelen", "Désactiver", "Deaktivieren", "Deshabilitar", "Disabilita"],
    ["Properties", "Eigenschappen", "Propriétés", "Eigenschaften", "Propiedades", "Proprietà"],
    ["Disconnect", "Verbinding verbreken", "Déconnecter", "Trennen", "Desconectar", "Disconnetti"],
    ["Sign off", "Afmelden", "Fermer la session", "Abmelden", "Cerrar sesión", "Esci"],
    ["Start", "Starten", "Démarrer", "Starten", "Iniciar", "Avvia"],
    ["Stop", "Stoppen", "Arrêter", "Beenden", "Detener", "Arresta"],
    ["Restart", "Opnieuw starten", "Redémarrer", "Neu starten", "Reiniciar", "Riavvia"],
    ["Listening only", "Alleen luisterend", "Écoute uniquement", "Nur lauschende", "Solo en escucha", "Solo in ascolto"],
    ["Expand", "Uitvouwen", "Développer", "Erweitern", "Expandir", "Espandi"],
    ["Collapse", "Samenvouwen", "Réduire", "Reduzieren", "Contraer", "Comprimi"],
    ["Switch to", "Activeren", "Basculer vers", "Wechseln zu", "Cambiar a", "Passa a"],
    ["End process tree", "Processtructuur beëindigen", "Terminer l'arborescence du processus", "Prozessstruktur beenden", "Finalizar árbol de procesos", "Termina albero dei processi"],
    ["Create memory dump file", "Geheugendumpbestand maken", "Créer un fichier de vidage de la mémoire", "Speicherabbilddatei erstellen", "Crear archivo de volcado de memoria", "Crea file di dump della memoria"],
    ["Go to details", "Naar details", "Accéder aux détails", "Zu Details wechseln", "Ir a detalles", "Vai ai dettagli"],
    ["Open file location", "Bestandslocatie openen", "Ouvrir l'emplacement du fichier", "Dateipfad öffnen", "Abrir ubicación del archivo", "Apri percorso file"],
    ["Search online", "Online zoeken", "Rechercher en ligne", "Online suchen", "Buscar en línea", "Cerca online"],
    ["Set priority", "Prioriteit instellen", "Définir la priorité", "Priorität festlegen", "Establecer prioridad", "Imposta priorità"],
    ["Realtime", "Realtime", "Temps réel", "Echtzeit", "Tiempo real", "Tempo reale"],
    ["High", "Hoog", "Haute", "Hoch", "Alta", "Alta"],
    ["Above normal", "Hoger dan normaal", "Supérieure à la normale", "Höher als normal", "Por encima de lo normal", "Superiore al normale"],
    ["Normal", "Normaal", "Normale", "Normal", "Normal", "Normale"],
    ["Below normal", "Lager dan normaal", "Inférieure à la normale", "Niedriger als normal", "Por debajo de lo normal", "Inferiore al normale"],
    ["Low", "Laag", "Basse", "Niedrig", "Baja", "Bassa"],
    ["Set affinity", "Affiniteit instellen", "Définir l'affinité", "Zugehörigkeit festlegen", "Establecer afinidad", "Imposta affinità"],
    ["Go to service(s)", "Naar service(s) gaan", "Accéder au(x) service(s)", "Zu Dienst(en) wechseln", "Ir a servicio(s)", "Vai ai servizi"],
    ["Open Services", "Services openen", "Ouvrir les services", "Dienste öffnen", "Abrir servicios", "Apri servizi"],
    ["Manage user accounts", "Gebruikersaccounts beheren", "Gérer les comptes d'utilisateurs", "Benutzerkonten verwalten", "Administrar cuentas de usuario", "Gestisci account utente"],
    ["Change graph to", "Grafiek wijzigen in", "Changer le graphique en", "Diagramm ändern in", "Cambiar gráfico a", "Cambia grafico in"],
    ["Overall utilization", "Totaal gebruik", "Utilisation globale", "Gesamtauslastung", "Uso general", "Utilizzo complessivo"],
    // --- columns ---
    ["Name", "Naam", "Nom", "Name", "Nombre", "Nome"],
    ["Status", "Status", "Statut", "Status", "Estado", "Stato"],
    ["CPU", "Processor", "Processeur", "CPU", "CPU", "CPU"],
    ["Memory", "Geheugen", "Mémoire", "Arbeitsspeicher", "Memoria", "Memoria"],
    ["Disk", "Schijf", "Disque", "Datenträger", "Disco", "Disco"],
    ["GPU", "GPU", "GPU", "GPU", "GPU", "GPU"],
    ["User", "Gebruiker", "Utilisateur", "Benutzer", "Usuario", "Utente"],
    ["PID", "PID", "PID", "PID", "PID", "PID"],
    ["User name", "Gebruikersnaam", "Nom d'utilisateur", "Benutzername", "Nombre de usuario", "Nome utente"],
    ["Memory (private working set)", "Geheugen (privéwerkset)", "Mémoire (plage de travail privée)", "Arbeitsspeicher (privater Arbeitssatz)", "Memoria (espacio de trabajo privado)", "Memoria (working set privato)"],
    ["Architecture", "Architectuur", "Architecture", "Architektur", "Arquitectura", "Architettura"],
    ["Description", "Beschrijving", "Description", "Beschreibung", "Descripción", "Descrizione"],
    ["Listening ports", "Luisterende poorten", "Ports en écoute", "Lauschende Ports", "Puertos en escucha", "Porte in ascolto"],
    ["Group", "Groep", "Groupe", "Gruppe", "Grupo", "Gruppo"],
    ["Publisher", "Uitgever", "Éditeur", "Herausgeber", "Editor", "Editore"],
    ["Startup impact", "Invloed op opstarten", "Impact sur le démarrage", "Startauswirkungen", "Impacto de inicio", "Impatto all'avvio"],
    ["Process", "Proces", "Processus", "Prozess", "Proceso", "Processo"],
    ["Protocol", "Protocol", "Protocole", "Protokoll", "Protocolo", "Protocollo"],
    ["Local address", "Lokaal adres", "Adresse locale", "Lokale Adresse", "Dirección local", "Indirizzo locale"],
    ["Local port", "Lokale poort", "Port local", "Lokaler Port", "Puerto local", "Porta locale"],
    ["Remote address", "Extern adres", "Adresse distante", "Remoteadresse", "Dirección remota", "Indirizzo remoto"],
    ["Remote port", "Externe poort", "Port distant", "Remoteport", "Puerto remoto", "Porta remota"],
    ["State", "Status", "État", "Zustand", "Estado", "Stato"],
    // --- groups & statuses ---
    ["Apps", "Apps", "Applications", "Apps", "Aplicaciones", "App"],
    ["Background processes", "Achtergrondprocessen", "Processus en arrière-plan", "Hintergrundprozesse", "Procesos en segundo plano", "Processi in background"],
    ["Windows processes", "Windows-processen", "Processus Windows", "Windows-Prozesse", "Procesos de Windows", "Processi di Windows"],
    ["Suspended", "Onderbroken", "Suspendu", "Angehalten", "Suspendido", "Sospeso"],
    ["Not responding", "Reageert niet", "Ne répond pas", "Keine Rückmeldung", "No responde", "Non risponde"],
    ["Running", "Actief", "En cours d'exécution", "Wird ausgeführt", "En ejecución", "In esecuzione"],
    ["Disconnected", "Verbinding verbroken", "Déconnecté", "Getrennt", "Desconectado", "Disconnesso"],
    ["Enabled", "Ingeschakeld", "Activé", "Aktiviert", "Habilitado", "Abilitato"],
    ["Disabled", "Uitgeschakeld", "Désactivé", "Deaktiviert", "Deshabilitado", "Disabilitato"],
    ["Not measured", "Niet gemeten", "Non mesuré", "Nicht gemessen", "No medido", "Non misurato"],
    ["Stopped", "Gestopt", "Arrêté", "Beendet", "Detenido", "Arrestato"],
    ["Starting", "Wordt gestart", "Démarrage", "Wird gestartet", "Iniciando", "Avvio in corso"],
    ["Stopping", "Wordt gestopt", "Arrêt en cours", "Wird beendet", "Deteniendo", "Arresto in corso"],
    ["Paused", "Onderbroken", "En pause", "Angehalten", "En pausa", "In pausa"],
    ["Pausing", "Wordt onderbroken", "Mise en pause", "Wird angehalten", "Pausando", "Sospensione in corso"],
    ["Continuing", "Wordt hervat", "Reprise", "Wird fortgesetzt", "Reanudando", "Ripresa in corso"],
    ["Service Host", "Servicehost", "Hôte de service", "Diensthost", "Host de servicio", "Host di servizio"],
    ["Run as administrator for per-process network data", "Voer uit als administrator voor netwerkgegevens per proces", "Exécutez en tant qu'administrateur pour les données réseau par processus", "Als Administrator ausführen für Netzwerkdaten pro Prozess", "Ejecute como administrador para ver los datos de red por proceso", "Esegui come amministratore per i dati di rete per processo"],
    ["Last BIOS time: {0} seconds", "Laatste BIOS-tijd: {0} seconden", "Dernière durée du BIOS : {0} secondes", "Letzte BIOS-Zeit: {0} Sekunden", "Último tiempo de BIOS: {0} segundos", "Ultimo tempo BIOS: {0} secondi"],
    ["{0} connections", "{0} verbindingen", "{0} connexions", "{0} Verbindungen", "{0} conexiones", "{0} connessioni"],
    // --- performance ---
    ["% Utilization over 60 seconds", "% gebruik gedurende 60 seconden", "% d'utilisation sur 60 secondes", "% Auslastung über 60 Sekunden", "% de uso en 60 segundos", "% di utilizzo in 60 secondi"],
    ["60 seconds", "60 seconden", "60 secondes", "60 Sekunden", "60 segundos", "60 secondi"],
    ["Utilization", "Gebruik", "Utilisation", "Auslastung", "Uso", "Utilizzo"],
    ["Speed", "Snelheid", "Vitesse", "Geschwindigkeit", "Velocidad", "Velocità"],
    ["Threads", "Threads", "Threads", "Threads", "Subprocesos", "Thread"],
    ["Handles", "Ingangen", "Handles", "Handles", "Identificadores", "Handle"],
    ["Up time", "Tijd actief", "Temps d'activité", "Betriebszeit", "Tiempo activo", "Tempo di attività"],
    ["Base speed:", "Basissnelheid:", "Vitesse de base :", "Basisgeschwindigkeit:", "Velocidad base:", "Velocità di base:"],
    ["Sockets:", "Sockets:", "Sockets :", "Sockets:", "Sockets:", "Socket:"],
    ["Cores:", "Kernen:", "Cœurs :", "Kerne:", "Núcleos:", "Core:"],
    ["Logical processors", "Logische processors", "Processeurs logiques", "Logische Prozessoren", "Procesadores lógicos", "Processori logici"],
    ["Logical processors:", "Logische processors:", "Processeurs logiques :", "Logische Prozessoren:", "Procesadores lógicos:", "Processori logici:"],
    ["Virtualization:", "Virtualisatie:", "Virtualisation :", "Virtualisierung:", "Virtualización:", "Virtualizzazione:"],
    ["L1 cache:", "L1-cache:", "Cache L1 :", "L1-Cache:", "Caché L1:", "Cache L1:"],
    ["L2 cache:", "L2-cache:", "Cache L2 :", "L2-Cache:", "Caché L2:", "Cache L2:"],
    ["L3 cache:", "L3-cache:", "Cache L3 :", "L3-Cache:", "Caché L3:", "Cache L3:"],
    ["Memory usage", "Geheugenverbruik", "Utilisation de la mémoire", "Speicherauslastung", "Uso de memoria", "Utilizzo memoria"],
    ["Memory composition", "Geheugensamenstelling", "Composition de la mémoire", "Speicherzusammensetzung", "Composición de la memoria", "Composizione della memoria"],
    ["In use (Compressed)", "In gebruik (gecomprimeerd)", "Utilisée (compressée)", "In Verwendung (komprimiert)", "En uso (comprimida)", "In uso (compressa)"],
    ["Available", "Beschikbaar", "Disponible", "Verfügbar", "Disponible", "Disponibile"],
    ["Committed", "Toegewezen", "Validée", "Zugesichert", "Confirmada", "Allocata"],
    ["Cached", "In cache", "Mise en cache", "Zwischengespeichert", "En caché", "Memorizzata nella cache"],
    ["Paged pool", "Wisselbare pool", "Réserve paginée", "Ausgelagerter Pool", "Bloque paginado", "Pool di paging"],
    ["Non-paged pool", "Niet-wisselbare pool", "Réserve non paginée", "Nicht ausgelagerter Pool", "Bloque no paginado", "Pool non di paging"],
    ["Speed:", "Snelheid:", "Vitesse :", "Geschwindigkeit:", "Velocidad:", "Velocità:"],
    ["Slots used:", "Gebruikte sleuven:", "Emplacements utilisés :", "Verwendete Steckplätze:", "Ranuras usadas:", "Slot utilizzati:"],
    ["Form factor:", "Vormfactor:", "Facteur de forme :", "Formfaktor:", "Factor de forma:", "Fattore di forma:"],
    ["Hardware reserved:", "Gereserveerd voor hardware:", "Réservée au matériel :", "Für Hardware reserviert:", "Reservada para hardware:", "Riservata all'hardware:"],
    ["{0} of {1}", "{0} van {1}", "{0} sur {1}", "{0} von {1}", "{0} de {1}", "{0} di {1}"],
    ["Disk {0}", "Schijf {0}", "Disque {0}", "Datenträger {0}", "Disco {0}", "Disco {0}"],
    ["Active time", "Actieve tijd", "Temps d'activité", "Aktive Zeit", "Tiempo activo", "Tempo di attività"],
    ["Disk transfer rate", "Schijfoverdrachtssnelheid", "Taux de transfert du disque", "Datenträgerübertragungsrate", "Velocidad de transferencia del disco", "Velocità di trasferimento del disco"],
    ["Average response time", "Gemiddelde reactietijd", "Temps de réponse moyen", "Durchschnittliche Antwortzeit", "Tiempo medio de respuesta", "Tempo medio di risposta"],
    ["Read speed", "Leessnelheid", "Vitesse de lecture", "Lesegeschwindigkeit", "Velocidad de lectura", "Velocità di lettura"],
    ["Write speed", "Schrijfsnelheid", "Vitesse d'écriture", "Schreibgeschwindigkeit", "Velocidad de escritura", "Velocità di scrittura"],
    ["Capacity:", "Capaciteit:", "Capacité :", "Kapazität:", "Capacidad:", "Capacità:"],
    ["System disk:", "Systeemschijf:", "Disque système :", "Systemdatenträger:", "Disco del sistema:", "Disco di sistema:"],
    ["Type:", "Type:", "Type :", "Typ:", "Tipo:", "Tipo:"],
    ["Yes", "Ja", "Oui", "Ja", "Sí", "Sì"],
    ["No", "Nee", "Non", "Nein", "No", "No"],
    ["Throughput", "Doorvoer", "Débit", "Durchsatz", "Velocidad de transmisión", "Velocità effettiva"],
    ["Send", "Verzenden", "Envoyer", "Senden", "Enviar", "Invio"],
    ["Receive", "Ontvangen", "Recevoir", "Empfangen", "Recibir", "Ricezione"],
    ["Adapter name:", "Adapternaam:", "Nom de la carte :", "Adaptername:", "Nombre del adaptador:", "Nome scheda:"],
    ["Connection type:", "Type verbinding:", "Type de connexion :", "Verbindungstyp:", "Tipo de conexión:", "Tipo di connessione:"],
    ["Link speed:", "Verbindingssnelheid:", "Vitesse de la liaison :", "Verbindungsgeschwindigkeit:", "Velocidad de vínculo:", "Velocità collegamento:"],
    ["IPv4 address:", "IPv4-adres:", "Adresse IPv4 :", "IPv4-Adresse:", "Dirección IPv4:", "Indirizzo IPv4:"],
    ["IPv6 address:", "IPv6-adres:", "Adresse IPv6 :", "IPv6-Adresse:", "Dirección IPv6:", "Indirizzo IPv6:"],
    ["Dedicated GPU memory usage", "Gebruik van toegewezen GPU-geheugen", "Utilisation de la mémoire GPU dédiée", "Nutzung des dedizierten GPU-Speichers", "Uso de memoria de GPU dedicada", "Utilizzo memoria GPU dedicata"],
    ["Shared GPU memory usage", "Gebruik van gedeeld GPU-geheugen", "Utilisation de la mémoire GPU partagée", "Nutzung des gemeinsamen GPU-Speichers", "Uso de memoria de GPU compartida", "Utilizzo memoria GPU condivisa"],
    ["Dedicated GPU memory", "Toegewezen GPU-geheugen", "Mémoire GPU dédiée", "Dedizierter GPU-Speicher", "Memoria de GPU dedicada", "Memoria GPU dedicata"],
    ["Shared GPU memory", "Gedeeld GPU-geheugen", "Mémoire GPU partagée", "Gemeinsamer GPU-Speicher", "Memoria de GPU compartida", "Memoria GPU condivisa"],
    ["GPU Memory", "GPU-geheugen", "Mémoire GPU", "GPU-Speicher", "Memoria de GPU", "Memoria GPU"],
    // --- settings ---
    ["App theme", "App-thema", "Thème de l'application", "App-Design", "Tema de la aplicación", "Tema dell'app"],
    ["Select which app theme to display", "Selecteer welk app-thema wordt weergegeven", "Sélectionnez le thème de l'application à afficher", "Wählen Sie das anzuzeigende App-Design aus", "Seleccione qué tema de la aplicación se muestra", "Seleziona il tema dell'app da visualizzare"],
    ["Use system setting", "Systeeminstelling gebruiken", "Utiliser le paramètre système", "Systemeinstellung verwenden", "Usar la configuración del sistema", "Usa impostazione di sistema"],
    ["Light", "Licht", "Clair", "Hell", "Claro", "Chiaro"],
    ["Dark", "Donker", "Sombre", "Dunkel", "Oscuro", "Scuro"],
    ["Language", "Taal", "Langue", "Sprache", "Idioma", "Lingua"],
    ["Select the display language", "Selecteer de weergavetaal", "Sélectionnez la langue d'affichage", "Wählen Sie die Anzeigesprache aus", "Seleccione el idioma de la interfaz", "Seleziona la lingua di visualizzazione"],
    ["Default start page", "Standaardstartpagina", "Page de démarrage par défaut", "Standardstartseite", "Página de inicio predeterminada", "Pagina iniziale predefinita"],
    ["Select the page you see when LightTM opens", "Selecteer de pagina die u ziet wanneer LightTM wordt geopend", "Sélectionnez la page affichée à l'ouverture de LightTM", "Wählen Sie die Seite aus, die beim Öffnen von LightTM angezeigt wird", "Seleccione la página que se muestra al abrir LightTM", "Seleziona la pagina visualizzata all'apertura di LightTM"],
    ["Real time update speed", "Snelheid van realtime-updates", "Vitesse de mise à jour en temps réel", "Echtzeit-Aktualisierungsgeschwindigkeit", "Velocidad de actualización en tiempo real", "Velocità di aggiornamento in tempo reale"],
    ["How often the data refreshes", "Hoe vaak de gegevens worden vernieuwd", "Fréquence d'actualisation des données", "Wie oft die Daten aktualisiert werden", "Con qué frecuencia se actualizan los datos", "Frequenza di aggiornamento dei dati"],
    ["High (0.5 s)", "Hoog (0,5 s)", "Élevée (0,5 s)", "Hoch (0,5 s)", "Alta (0,5 s)", "Alta (0,5 s)"],
    ["Normal (1 s)", "Normaal (1 s)", "Normale (1 s)", "Normal (1 s)", "Normal (1 s)", "Normale (1 s)"],
    ["Low (4 s)", "Laag (4 s)", "Basse (4 s)", "Niedrig (4 s)", "Baja (4 s)", "Bassa (4 s)"],
    ["Window management", "Vensterbeheer", "Gestion des fenêtres", "Fensterverwaltung", "Administración de ventanas", "Gestione finestre"],
    ["Always on top", "Altijd op voorgrond", "Toujours visible", "Immer im Vordergrund", "Siempre visible", "Sempre in primo piano"],
    ["Minimize on use", "Minimaliseren bij gebruik", "Réduire à l'utilisation", "Bei Verwendung minimieren", "Minimizar al usar", "Riduci a icona dopo l'uso"],
    ["LightTM — a lightweight Task Manager. Per-process network data needs administrator rights.", "LightTM — een lichtgewicht Taakbeheer. Netwerkgegevens per proces vereisen administratorrechten.", "LightTM — un Gestionnaire des tâches léger. Les données réseau par processus nécessitent des droits d'administrateur.", "LightTM – ein schlanker Task-Manager. Netzwerkdaten pro Prozess erfordern Administratorrechte.", "LightTM: un Administrador de tareas ligero. Los datos de red por proceso requieren derechos de administrador.", "LightTM - una Gestione attività leggera. I dati di rete per processo richiedono diritti di amministratore."],
    // --- dialogs & messages ---
    ["Processor affinity", "Processoraffiniteit", "Affinité du processeur", "Prozessorzugehörigkeit", "Afinidad del procesador", "Affinità processore"],
    ["Which processors are allowed to run \"{0}\"?", "Welke processors kunnen worden gebruikt voor \"{0}\"?", "Quels processeurs peuvent exécuter « {0} » ?", "Welche Prozessoren dürfen „{0}“ ausführen?", "¿Qué procesadores pueden ejecutar \"{0}\"?", "Quali processori possono eseguire \"{0}\"?"],
    ["<All processors>", "<Alle processors>", "<Tous les processeurs>", "<Alle Prozessoren>", "<Todos los procesadores>", "<Tutti i processori>"],
    ["Cancel", "Annuleren", "Annuler", "Abbrechen", "Cancelar", "Annulla"],
    ["The process must be allowed to run on at least one processor.", "Het proces moet op ten minste één processor kunnen worden uitgevoerd.", "Le processus doit pouvoir s'exécuter sur au moins un processeur.", "Der Prozess muss auf mindestens einem Prozessor ausgeführt werden dürfen.", "El proceso debe poder ejecutarse en al menos un procesador.", "Il processo deve poter essere eseguito su almeno un processore."],
    ["Do you want to end the process tree of {0}?\n\nIf an open program is associated with this process, it will close and you will lose any unsaved data.", "Wilt u de processtructuur van {0} beëindigen?\n\nAls er een geopend programma aan dit proces is gekoppeld, wordt het gesloten en gaan niet-opgeslagen gegevens verloren.", "Voulez-vous terminer l'arborescence du processus {0} ?\n\nSi un programme ouvert est associé à ce processus, il sera fermé et vous perdrez les données non enregistrées.", "Möchten Sie die Prozessstruktur von {0} beenden?\n\nWenn diesem Prozess ein geöffnetes Programm zugeordnet ist, wird es geschlossen, und nicht gespeicherte Daten gehen verloren.", "¿Desea finalizar el árbol de procesos de {0}?\n\nSi hay un programa abierto asociado a este proceso, se cerrará y perderá los datos no guardados.", "Terminare l'albero dei processi di {0}?\n\nSe a questo processo è associato un programma aperto, verrà chiuso e i dati non salvati andranno persi."],
    ["Do you want to end {0}?\n\nIf an open program is associated with this process, it will close and you will lose any unsaved data. Ending a system process might result in system instability.", "Wilt u {0} beëindigen?\n\nAls er een geopend programma aan dit proces is gekoppeld, wordt het gesloten en gaan niet-opgeslagen gegevens verloren. Het beëindigen van een systeemproces kan het systeem instabiel maken.", "Voulez-vous terminer {0} ?\n\nSi un programme ouvert est associé à ce processus, il sera fermé et vous perdrez les données non enregistrées. Terminer un processus système peut rendre le système instable.", "Möchten Sie {0} beenden?\n\nWenn diesem Prozess ein geöffnetes Programm zugeordnet ist, wird es geschlossen, und nicht gespeicherte Daten gehen verloren. Das Beenden eines Systemprozesses kann das System instabil machen.", "¿Desea finalizar {0}?\n\nSi hay un programa abierto asociado a este proceso, se cerrará y perderá los datos no guardados. Finalizar un proceso del sistema puede provocar inestabilidad.", "Terminare {0}?\n\nSe a questo processo è associato un programma aperto, verrà chiuso e i dati non salvati andranno persi. La chiusura di un processo di sistema può rendere instabile il sistema."],
    ["Do you want to turn on Efficiency mode for {0}?\n\nThis is a Windows process; lowering its priority might cause system instability.", "Wilt u de efficiëntiemodus inschakelen voor {0}?\n\nDit is een Windows-proces; een lagere prioriteit kan het systeem instabiel maken.", "Voulez-vous activer le mode efficacité pour {0} ?\n\nIl s'agit d'un processus Windows ; réduire sa priorité peut rendre le système instable.", "Möchten Sie den Effizienzmodus für {0} aktivieren?\n\nDies ist ein Windows-Prozess; eine niedrigere Priorität kann das System instabil machen.", "¿Desea activar el modo de eficiencia para {0}?\n\nEs un proceso de Windows; reducir su prioridad puede provocar inestabilidad del sistema.", "Attivare la modalità efficienza per {0}?\n\nÈ un processo di Windows; ridurne la priorità può rendere instabile il sistema."],
    ["The file has been successfully created.\n\nThe file is located at:\n{0}", "Het bestand is gemaakt.\n\nU kunt het bestand vinden in:\n{0}", "Le fichier a été créé.\n\nIl se trouve à l'emplacement :\n{0}", "Die Datei wurde erstellt.\n\nSpeicherort:\n{0}", "El archivo se ha creado correctamente.\n\nSe encuentra en:\n{0}", "Il file è stato creato.\n\nPercorso del file:\n{0}"],
    ["Are you sure you want to disconnect {0}?\n\nAny unsaved data might be lost.", "Weet u zeker dat u de verbinding van {0} wilt verbreken?\n\nNiet-opgeslagen gegevens kunnen verloren gaan.", "Voulez-vous vraiment déconnecter {0} ?\n\nLes données non enregistrées risquent d'être perdues.", "Möchten Sie {0} wirklich trennen?\n\nNicht gespeicherte Daten können verloren gehen.", "¿Seguro que desea desconectar a {0}?\n\nEs posible que se pierdan los datos no guardados.", "Disconnettere {0}?\n\nI dati non salvati potrebbero andare persi."],
    ["Are you sure you want to sign off {0}?\n\nAny unsaved data might be lost.", "Weet u zeker dat u {0} wilt afmelden?\n\nNiet-opgeslagen gegevens kunnen verloren gaan.", "Voulez-vous vraiment fermer la session de {0} ?\n\nLes données non enregistrées risquent d'être perdues.", "Möchten Sie {0} wirklich abmelden?\n\nNicht gespeicherte Daten können verloren gehen.", "¿Seguro que desea cerrar la sesión de {0}?\n\nEs posible que se pierdan los datos no guardados.", "Disconnettere la sessione di {0}?\n\nI dati non salvati potrebbero andare persi."],
    ["Do you want to change the priority of {0} to {1}?\n\nChanging the priority of certain processes could cause system instability.", "Wilt u de prioriteit van {0} wijzigen in {1}?\n\nHet wijzigen van de prioriteit van bepaalde processen kan het systeem instabiel maken.", "Voulez-vous définir la priorité de {0} sur {1} ?\n\nModifier la priorité de certains processus peut rendre le système instable.", "Möchten Sie die Priorität von {0} in {1} ändern?\n\nDas Ändern der Priorität bestimmter Prozesse kann das System instabil machen.", "¿Desea cambiar la prioridad de {0} a {1}?\n\nCambiar la prioridad de ciertos procesos puede provocar inestabilidad del sistema.", "Modificare la priorità di {0} in {1}?\n\nLa modifica della priorità di alcuni processi può rendere instabile il sistema."],
    ["Access is denied. Run LightTM as administrator to manage this process.", "Toegang geweigerd. Voer LightTM uit als administrator om dit proces te beheren.", "Accès refusé. Exécutez LightTM en tant qu'administrateur pour gérer ce processus.", "Zugriff verweigert. Führen Sie LightTM als Administrator aus, um diesen Prozess zu verwalten.", "Acceso denegado. Ejecute LightTM como administrador para administrar este proceso.", "Accesso negato. Esegui LightTM come amministratore per gestire questo processo."],
    ["The process no longer exists.", "Het proces bestaat niet meer.", "Le processus n'existe plus.", "Der Prozess ist nicht mehr vorhanden.", "El proceso ya no existe.", "Il processo non esiste più."],
    ["The operation failed (error {0}).", "De bewerking is mislukt (fout {0}).", "L'opération a échoué (erreur {0}).", "Der Vorgang ist fehlgeschlagen (Fehler {0}).", "Error en la operación (error {0}).", "Operazione non riuscita (errore {0})."],
    ["Create new task", "Nieuwe taak maken", "Créer une tâche", "Neuen Task erstellen", "Crear nueva tarea", "Crea nuova attività"],
    ["Type the name of a program, folder, document, or Internet resource, and Windows will open it for you.", "Typ de naam van een programma, map, document of internetbron. Windows opent dit vervolgens voor u.", "Entrez le nom d'un programme, dossier, document ou ressource Internet, et Windows l'ouvrira pour vous.", "Geben Sie den Namen eines Programms, Ordners, Dokuments oder einer Internetressource an.", "Escriba el nombre del programa, carpeta, documento o recurso de Internet que desea abrir con Windows.", "Digitare il nome del programma, della cartella, del documento o della risorsa Internet da aprire con Windows."],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_complete() {
        let mut seen = std::collections::HashSet::new();
        for row in TABLE {
            assert!(seen.insert(row[0]), "duplicate key {}", row[0]);
            for (i, s) in row.iter().enumerate() {
                assert!(!s.is_empty(), "empty translation {} for {}", i, row[0]);
                let placeholders = |x: &str| (0..4).filter(|n| x.contains(&format!("{{{n}}}"))).count();
                assert_eq!(placeholders(s), placeholders(row[0]), "placeholder mismatch in {} ({})", row[0], LANGUAGES[i]);
            }
        }
    }
}

//! Names of buttons in German, French, Spanish, Italian, Portuguese and Dutch. Short closed lists, not a translation: what is
//! on none of them asks, as before. Yes, OK and continue are on none on purpose, and neither is a word that may mean one of
//! them as well, such as "weiter", "verder", "avanti" or "avançar".
//!
//! The ways out and the harmless words only count if a whole name is one of them. The words for what is dangerous also count
//! inside a longer name, like the English ones.

/// Cancel, close, no, not now, back.
pub const WAY_OUT: &str = "abbrechen|schließen|schliessen|nein|nicht jetzt|zurück|\
                           annuler|fermer|non|pas maintenant|retour|\
                           cancelar|cerrar|no|ahora no|atrás|volver|\
                           annulla|chiudi|non ora|non adesso|indietro|\
                           fechar|não|agora não|voltar|\
                           annuleren|sluiten|nee|niet nu|terug";

/// Next, previous, more, search, play, pause, mute, full screen. Only for web pages.
pub const PAGE_HARMLESS: &str = "nächste|nächster|nächstes|nächste seite|vorherige|vorheriger|vorherige seite|mehr|mehr anzeigen|mehr laden|suche|suchen|\
                                 abspielen|wiedergabe|pause|stumm|stummschalten|ton aus|vollbild|\
                                 suivant|suivante|page suivante|précédent|précédente|page précédente|voir plus|afficher plus|plus d'options|rechercher|recherche|\
                                 lire|lecture|mettre en pause|couper le son|désactiver le son|plein écran|\
                                 siguiente|página siguiente|anterior|página anterior|más|ver más|mostrar más|buscar|reproducir|pausa|pausar|silenciar|\
                                 pantalla completa|\
                                 successivo|successiva|pagina successiva|precedente|pagina precedente|altro|mostra altro|cerca|riproduci|disattiva audio|\
                                 schermo intero|\
                                 próximo|próxima|seguinte|página seguinte|próxima página|mais|ver mais|mostrar mais|pesquisar|procurar|reproduzir|tocar|\
                                 desativar som|ecrã inteiro|tela cheia|\
                                 volgende|volgende pagina|vorige|vorige pagina|meer|meer weergeven|toon meer|zoeken|afspelen|pauze|pauzeren|dempen|geluid uit|\
                                 volledig scherm";

pub const SEND: &str = "senden|absenden|veröffentlichen|posten|teilen|anrufen|einladen|beitreten|weiterleiten|\
                        envoyer|publier|partager|appeler|inviter|rejoindre|transférer|\
                        enviar|publicar|compartir|llamar|invitar|unirse|reenviar|\
                        invia|inviare|pubblica|condividi|chiama|invita|partecipa|inoltra|\
                        compartilhar|partilhar|ligar|chamar|convidar|participar|encaminhar|reencaminhar|\
                        verzenden|verzend|verstuur|versturen|publiceren|plaatsen|delen|bellen|uitnodigen|deelnemen|doorsturen";

/// Buy and pay.
pub const PAY: &str = "kaufen|bezahlen|zahlen|bestellen|zur kasse|abonnieren|spenden|buchen|überweisen|verkaufen|zahlungspflichtig|kostenpflichtig|\
                       acheter|payer|commander|passer la commande|s'abonner|faire un don|réserver|virer|vendre|paiement|\
                       comprar|pagar|realizar pedido|hacer pedido|tramitar pedido|finalizar compra|pedir|suscribirse|suscribirme|donar|reservar|transferir|vender|\
                       compra|acquista|comprare|paga|pagare|abbonati|dona|prenota|trasferisci|vendi|vai alla cassa|\
                       encomendar|finalizar pedido|assinar|subscrever|doar|\
                       kopen|koop|betalen|bestelling plaatsen|abonneren|doneren|boeken|overmaken|verkopen|afrekenen";

pub const DELETE: &str = "löschen|entfernen|zurücksetzen|verwerfen|deinstallieren|nicht speichern|papierkorb leeren|\
                          supprimer|effacer|retirer|réinitialiser|désinstaller|ne pas enregistrer|vider la corbeille|\
                          eliminar|borrar|suprimir|quitar|restablecer|descartar|desinstalar|vaciar la papelera|no guardar|\
                          elimina|eliminare|cancella|cancellare|rimuovi|rimuovere|svuota|reimposta|disinstalla|non salvare|\
                          excluir|apagar|remover|redefinir|não salvar|não guardar|\
                          verwijderen|verwijder|alles wissen|weggooien|prullenbak legen|niet bewaren";

pub const INSTALL: &str = "installieren|ausführen|erlauben|zulassen|trotzdem öffnen|aktivieren|jetzt aktualisieren|autorisieren|genehmigen|\
                           installer|exécuter|autoriser|activer|ouvrir quand même|mettre à jour maintenant|approuver|\
                           instalar|ejecutar|permitir|activar|autorizar|aprobar|actualizar ahora|abrir igualmente|\
                           installa|installare|esegui|consenti|attiva|autorizza|approva|aggiorna ora|apri comunque|\
                           executar|ativar|aprovar|atualizar agora|abrir mesmo assim|\
                           installeren|installeer|uitvoeren|toestaan|activeren|autoriseren|goedkeuren|nu bijwerken|toch openen";

/// What hands something in. Not confirm, accept or continue. It asks every time, as anything in another language does.
pub const SUBMIT: &str = "einreichen|antworten|kommentieren|registrieren|anmelden|konto erstellen|\
                          soumettre|répondre|commenter|s'inscrire|se connecter|créer un compte|\
                          responder|comentar|registrarse|iniciar sesión|crear cuenta|\
                          rispondi|commenta|registrati|accedi|crea account|\
                          registar|registrar|iniciar sessão|criar conta|\
                          indienen|reageren|registreren|inloggen|aanmelden|account aanmaken";

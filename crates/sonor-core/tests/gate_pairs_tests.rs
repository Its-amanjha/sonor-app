use sonor_core::cleanup::gates::{evaluate_gates, GateReason, GateVerdict};

fn pass(raw: &str, cleaned: &str) {
    let verdict = evaluate_gates(raw, cleaned);
    assert_eq!(
        verdict,
        GateVerdict::Pass,
        "expected PASS for raw={:?} cleaned={:?}",
        raw,
        cleaned
    );
}

fn fail(raw: &str, cleaned: &str, check: fn(&GateReason) -> bool, label: &str) {
    match evaluate_gates(raw, cleaned) {
        GateVerdict::Fail(reason) if check(&reason) => {}
        other => panic!(
            "expected {} failure for raw={:?} cleaned={:?}, got {:?}",
            label, raw, cleaned, other
        ),
    }
}

fn lost_entity(r: &GateReason) -> bool {
    matches!(r, GateReason::LostEntity(_))
}
fn banned(r: &GateReason) -> bool {
    matches!(r, GateReason::BannedPattern(_))
}
fn over_deletion(r: &GateReason) -> bool {
    matches!(r, GateReason::OverDeletion)
}
fn answered(r: &GateReason) -> bool {
    matches!(r, GateReason::Answered)
}

// ---------------------------------------------------------------- bad pairs

#[test]
fn bad_pairs_numbers_of_any_length_are_kept() {
    fail(
        "Call me at 9876543210 tomorrow.",
        "Call me tomorrow.",
        lost_entity,
        "lost long number",
    );
    fail(
        "My number is 5.",
        "My number is five.",
        lost_entity,
        "lost single digit",
    );
    fail(
        "The code is 42.",
        "The code is forty two.",
        lost_entity,
        "lost two digit number",
    );
    fail(
        "I will be there at 5pm",
        "I will be there.",
        lost_entity,
        "lost time digit",
    );
    fail(
        "Take the 3rd exit",
        "Take the third exit",
        lost_entity,
        "lost ordinal digit",
    );
    fail(
        "The room is 12B",
        "The room is twelve B",
        lost_entity,
        "lost room number",
    );
    fail(
        "Send 1000 dollars to account 12345678.",
        "Send a thousand dollars to the account.",
        lost_entity,
        "lost amounts",
    );
}

#[test]
fn bad_pairs_addresses_are_kept() {
    fail(
        "Send it to sam@studio.example please.",
        "Send it to Sam please.",
        lost_entity,
        "lost email",
    );
    fail(
        "Email me at sam@studio.example.",
        "Email me.",
        lost_entity,
        "lost email at end",
    );
    fail(
        "Contact me at a.b@c.co.uk tomorrow.",
        "Contact me tomorrow.",
        lost_entity,
        "lost dotted email",
    );
    fail(
        "Open https://example.com/docs now.",
        "Open the docs now.",
        lost_entity,
        "lost https url",
    );
    fail(
        "Go to example.com for details.",
        "Go there for details.",
        lost_entity,
        "lost bare domain",
    );
    fail(
        "See www.example.org for more",
        "See the site for more",
        lost_entity,
        "lost www address",
    );
    fail(
        "Read http://docs.rs/sonor first",
        "Read the docs first",
        lost_entity,
        "lost http url",
    );
}

#[test]
fn bad_pairs_chatty_output_is_rejected() {
    fail(
        "Hello world",
        "Sure, here is your text: Hello world",
        banned,
        "sure prefix",
    );
    fail(
        "What is the capital",
        "As an AI I cannot help with that",
        banned,
        "as an AI",
    );
    fail(
        "Clean this up",
        "Certainly! Here is the cleaned text",
        banned,
        "certainly prefix",
    );
    fail(
        "Fix this please",
        "Here is the fixed version: fix this please",
        banned,
        "here is prefix",
    );
    fail(
        "I need to send an email",
        "I'm sorry, I can't do that",
        banned,
        "apology",
    );
    fail(
        "Remind me tomorrow",
        "Of course, I will remind you",
        banned,
        "of course",
    );
    fail(
        "Write down the idea",
        "Output: write down the idea",
        banned,
        "output label",
    );
    fail(
        "Send the invoice",
        "Transcript: send the invoice",
        banned,
        "transcript label",
    );
    fail(
        "Let me know the plan",
        "Hope this helps! The plan is ready",
        banned,
        "hope this helps",
    );
    fail(
        "Click the link",
        "Click the link. Let me know if you need anything else.",
        banned,
        "let me know if",
    );
    fail(
        "Good morning",
        "Good morning! How can I help you today?",
        banned,
        "how can I help",
    );
    fail(
        "I need the report by Friday",
        "Sure! I've cleaned that up for you",
        banned,
        "sure exclamation",
    );
    fail(
        "Make a list of the tasks",
        "Great question! Here is a list of the tasks",
        banned,
        "great question",
    );
    fail(
        "Please write a short note to Sam",
        "Here's a short note to Sam",
        banned,
        "here's prefix",
    );
}

#[test]
fn bad_pairs_answering_the_speaker_is_rejected() {
    fail(
        "What is the capital of France?",
        "The capital of France is Paris.",
        answered,
        "answered question, lost question mark",
    );
    fail(
        "What is the capital of France?",
        "It is Paris",
        answered,
        "answered with it is",
    );
    fail(
        "How are you",
        "I am fine thanks",
        answered,
        "answered how are you",
    );
    fail(
        "Do you want to meet tomorrow?",
        "Yes, tomorrow works.",
        answered,
        "answered with yes",
    );
    fail(
        "What time is the meeting?",
        "The meeting is at 3.",
        answered,
        "question replaced by answer",
    );
    fail(
        "How do I reset the router",
        "Press the reset button for ten seconds",
        answered,
        "replaced question with instructions",
    );
    // Rejected either as an answer or as lost numbers; both mean "do not use this".
    fail(
        "What is 2 plus 2?",
        "Two plus two is four.",
        |r| answered(r) || lost_entity(r),
        "answered a sum",
    );
}

#[test]
fn bad_pairs_over_deletion_is_rejected() {
    fail(
        "Please take this long message and shorten it as much as possible",
        "Take the message.",
        over_deletion,
        "big drop",
    );
    fail(
        "I was thinking that we should probably go to the store later to buy some milk",
        "Go to the store",
        over_deletion,
        "meaning dropped",
    );
    fail(
        "This is a fairly long sentence that should not be thrown away",
        "",
        over_deletion,
        "empty output",
    );
    fail(
        "Please remember to water the plants while we are away",
        "Water the plants.",
        over_deletion,
        "most words dropped",
    );
    fail(
        "The quick brown fox jumps over the lazy dog",
        "A fox.",
        over_deletion,
        "summarised away",
    );
}

// --------------------------------------------------------------- good pairs

#[test]
fn good_pairs_keep_numbers_addresses_and_meaning() {
    pass(
        "Call me at 9876543210 tomorrow.",
        "Call me at 9876543210 tomorrow.",
    );
    pass("My number is 5.", "My number is 5.");
    pass("The code is 42.", "The code is 42.");
    pass("Version 1.2.3 is out.", "Version 1.2.3 is out.");
    pass(
        "The meeting is at 10am in room 302.",
        "The meeting is at 10am in room 302.",
    );
    pass(
        "Send 1000 dollars to account 12345678.",
        "Send 1000 dollars to account 12345678.",
    );
    pass(
        "Send it to sam@studio.example please.",
        "Please send it to sam@studio.example.",
    );
    pass(
        "Contact me at a.b@c.co.uk tomorrow.",
        "Contact me at a.b@c.co.uk tomorrow.",
    );
    pass(
        "Open https://example.com/docs now.",
        "Open https://example.com/docs now.",
    );
    pass("Go to example.com for details.", "Go to example.com for details.");
    pass("See www.example.org for more", "See www.example.org for more.");
}

#[test]
fn good_pairs_ordinary_cleanups_pass() {
    pass("Hello world", "Hello world");
    pass(
        "Um, hello there, like, let's test this audio, uh, dictation.",
        "Hello there, let's test this audio, dictation.",
    );
    pass("Are you coming, uh?", "Are you coming?");
    pass(
        "What is the capital of France?",
        "What is the capital of France?",
    );
    pass("Why is this happening?", "Why is this happening?");
    pass("Can you send the file?", "Can you send the file?");
    pass("sure, I can do that", "Sure, I can do that.");
    pass("I am an AI researcher", "I am an AI researcher.");
    pass(
        "Please do not delete the notes.",
        "Please don't delete the notes.",
    );
    pass("Um, we should, like, leave now.", "We should leave now.");
    pass("No, I do not want that.", "No, I don't want that.");
    pass("Yes, I will be there at 5.", "Yes, I'll be there at 5.");
    pass(
        "Whisper wrote this, um, with fillers.",
        "Whisper wrote this with fillers.",
    );
    pass("I think this is, uh, good.", "I think this is good.");
    pass(
        "That is all, um. Next topic.",
        "That is all. Next topic.",
    );
    pass(
        "Okay. Um, we should go.",
        "Okay. We should go.",
    );
    pass(
        "The document is ready for review.",
        "The document is ready for review.",
    );
    pass(
        "Let's ship the release on Monday morning.",
        "Let's ship the release on Monday morning.",
    );
}

// --- Round 3: numbers are compared as whole numbers, with repeats counted ---

#[test]
fn bad_pairs_numbers_are_compared_as_whole_numbers() {
    fail(
        "Call 5 people",
        "Call 15 people",
        lost_entity,
        "5 became 15",
    );
    fail(
        "The total is 100 dollars",
        "The total is 1000 dollars",
        lost_entity,
        "100 became 1000",
    );
    fail(
        "Ring 555 and 555 again",
        "Ring 555 again",
        lost_entity,
        "repeat dropped",
    );
    fail(
        "We need 12 boxes",
        "We need 2 boxes",
        lost_entity,
        "12 became 2",
    );
    fail(
        "Room 30 is booked",
        "Room 3 is booked",
        lost_entity,
        "30 became 3",
    );
    fail(
        "Order 404 and 404 and 404",
        "Order 404 and 404",
        lost_entity,
        "one repeat dropped",
    );
}

#[test]
fn good_pairs_numbers_stay_whole_and_complete() {
    pass("Call 5 people", "Call 5 people");
    pass("The total is 100 dollars.", "The total is $100 dollars.");
    pass("Ring 555 and 555 again", "Ring 555 and 555 again");
    pass("It costs 1,000 dollars", "It costs 1000 dollars");
    pass("It costs 1000 dollars", "It costs 1,000 dollars");
    pass("We need 12 boxes", "We need 12 boxes.");
    pass("Order 404 and 404", "Order 404 and 404.");
}

#[test]
fn bad_pairs_decimal_points_are_kept() {
    fail(
        "Set the gain to 3.5 for this track.",
        "Set the gain to 35 for this track.",
        lost_entity,
        "3.5 became 35",
    );
}

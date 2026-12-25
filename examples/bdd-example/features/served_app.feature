Feature: The app under test
  `bdd_main!(|harness| ...)` serves the app in process, and relative URLs
  resolve against it.

  Scenario: Opening a page by its path
    Given I am on "/greeting"
    Then I should see the "Hello from the app" heading

Feature: What a site stores

  Background:
    Given I am on "/storage.html"

  Scenario: A stored value
    Given the stored value "color" is "blue"
    When I reload the page
    Then I should see "blue" in the element "#local-output"
    And the stored value "color" should be "blue"

  Scenario: Kept exactly as written
    Given the stored value "C:\temp\it's" is "C:\temp\it's"
    Then the stored value "C:\temp\it's" should be "C:\temp\it's"

  Scenario: Take a session to a later visit
    Given the stored value "token" is "abc123"
    And the cookie "session" is "xyz789"
    When I save the session as "signed-in.json"
    And I clear my cookies
    Given the stored value "token" is "gone"
    And I have the session "signed-in.json"
    When I go to "/storage.html"
    Then the stored value "token" should be "abc123"
    And the cookie "session" should be "xyz789"
